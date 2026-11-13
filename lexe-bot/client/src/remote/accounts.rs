//! The account's intents: signing up, in and out, locking and unlocking, the
//! password, and recovery. The password is stretched on the device, and the
//! server sees neither it nor the seed.

use std::time::Duration;

use lexe_bot_core::{
    api::{
        Account as BotAccount, AuthResponse, BotErrorKind, CloudSignup,
        CloudSponsorResponse, Empty, HomeStatus, LoginFinishRequest,
        LoginFinishResponse, LoginStartRequest, LoginStartResponse,
        PutHomeRequest, SetPasswordRequest, SignedPayload, SignedRequest,
        SignupRequest, SignupResponse,
    },
    ids::{AccountNumber, HomeId},
    keys::{
        AuthSecret, BotSeed, KdfParams, StretchedPassword, UnlockKey,
        validate_password,
    },
    log::HomeKind,
};
use lexe_cloud_core::{
    api::{
        SignedPayload as CloudPayload, SignedRequest as CloudSignedRequest,
        SponsorGrant,
    },
    keys::UserPk,
};
use lexe_crypto::rng::SysRng;
use secrecy::ExposeSecret;

use crate::{
    client::Session,
    intent::Intent,
    keys::Keys,
    remote::{Ctx, StoredAccount, TaskError, auth_request},
    view::{ErrorKind, ErrorView, SessionStep, SessionTask, TaskView},
};

/// What a password stretched into.
struct Stretched {
    auth: AuthSecret,
    unlock: UnlockKey,
}

impl Ctx {
    /// How many times a signup is tried while another for the same cloud
    /// home is under way, and how long apart.
    const SIGNUP_TRIES: u32 = 5;
    const SIGNUP_RETRY: Duration = match cfg!(test) {
        true => Duration::from_millis(10),
        false => Duration::from_secs(3),
    };

    pub(super) async fn account(&self, intent: Intent) {
        match intent {
            Intent::SignUp {
                password,
                email,
                invite,
            } => self.sign_up(password, email, invite).await,
            Intent::SignIn { account, password } =>
                self.sign_in(account, password).await,
            Intent::Recover {
                account,
                code,
                password,
            } => self.recover(account, code, password).await,
            Intent::Unlock { password } => self.unlock(password).await,
            Intent::Lock => self.lock_account().await,
            Intent::SignOut => self.sign_out().await,
            Intent::ChangePassword { current, password } =>
                self.change_password(current, password).await,
            _ => (),
        }
    }

    // --- Sign up and in --- //

    async fn sign_up(
        &self,
        password: String,
        email: Option<String>,
        invite: Option<String>,
    ) {
        let inputs = email.as_deref().into_iter().collect::<Vec<_>>();
        if let Err(e) = validate_password(&password, &inputs) {
            let error = ErrorView::new(ErrorKind::Password, e.to_string());
            return self.signed_out(error);
        }
        let task = SessionTask::SignUp;
        let signed_up = async {
            self.step(task, SessionStep::Stretching);
            let keys = Keys::from_rng(&mut SysRng::new());
            let kdf = KdfParams::from_rng(&mut SysRng::new());
            let stretched = self.stretch(password, kdf.clone()).await?;
            let sealed_seed =
                stretched.unlock.seal_seed(&mut SysRng::new(), &keys.seed);

            self.step(task, SessionStep::Contacting);
            let sponsor = self
                .bot
                .get::<CloudSponsorResponse>("/cloud/sponsor", None)
                .await?;
            let home = HomeId::from_rng(&mut SysRng::new());
            let now = self.now_secs();
            let user_key = keys.root.derive_user_key_pair();
            let grant = CloudPayload::SponsorGrant(SponsorGrant {
                user_pk: UserPk::from(*user_key.public_key()),
                issued_at: now,
                sponsor_pk: sponsor.sponsor_pk,
            });
            let signup = SignupRequest {
                pk: *keys.account.public_key(),
                issued_at: now,
                agent_pk: *keys.agent.derive_agent_key_pair().public_key(),
                kdf: kdf.clone(),
                auth_secret: stretched.auth,
                sealed_seed: sealed_seed.clone(),
                email: email.clone(),
                cloud: Some(CloudSignup {
                    home,
                    grant: CloudSignedRequest::sign(&user_key, &grant),
                }),
                invite,
            };
            let signed = SignedRequest::sign(
                &keys.account,
                &SignedPayload::Signup(signup),
            );
            let mut tries = 1;
            let response = loop {
                let posted = self
                    .bot
                    .post::<_, SignupResponse>("/signup", &signed, None)
                    .await;
                let pending = posted.as_ref().is_err_and(|e| {
                    e.bot_kind() == Some(BotErrorKind::SignupPending)
                });
                if !pending || tries == Self::SIGNUP_TRIES {
                    break posted?;
                }
                tries += 1;
                self.platform.sleep(Self::SIGNUP_RETRY).await;
            };

            let account = StoredAccount {
                number: response.account,
                email,
                kdf,
                sealed_seed,
                sealed_wallet_seed: None,
            };
            self.keep(&account, &keys).await?;
            Ok::<_, TaskError>((account, keys, home))
        };
        let (account, keys, home) = match signed_up.await {
            Ok(signed_up) => signed_up,
            Err(e) => return self.signed_out(e.view()),
        };

        let code = keys.seed.recovery_code().expose_secret().clone();
        let account = self.open(&account, keys);
        self.set_session(Session::RecoveryCode { code, account });
        if let Err(e) = self.register_cloud_home(home).await {
            self.error(e);
        }
        self.ready();
    }

    /// Tells the server of the cloud home that signing up created.
    async fn register_cloud_home(&self, home: HomeId) -> Result<(), TaskError> {
        // TODO(ai): Write the cloud home's `home` record, with its home key,
        // once records are signed.
        let token = self.token().await?;
        let request = PutHomeRequest {
            kind: HomeKind::Cloud,
            name: "Cloud".to_owned(),
        };
        let path = format!("/homes/{home}");
        self.bot
            .put::<_, HomeStatus>(&path, &request, Some(&token))
            .await?;
        Ok(())
    }

    async fn sign_in(&self, account: String, password: String) {
        let task = SessionTask::SignIn;
        let signed_in = async {
            let number = parse_number(&account)?;
            self.step(task, SessionStep::Contacting);
            let request = LoginStartRequest { account: number };
            let start = self
                .bot
                .post::<_, LoginStartResponse>("/login/start", &request, None)
                .await?;

            self.step(task, SessionStep::Stretching);
            let stretched = self.stretch(password, start.kdf.clone()).await?;

            self.step(task, SessionStep::Contacting);
            let request = LoginFinishRequest {
                account: number,
                auth_secret: stretched.auth,
            };
            let sealed = self
                .bot
                .post::<_, LoginFinishResponse>("/login/finish", &request, None)
                .await?;

            self.step(task, SessionStep::Unlocking);
            // The server took the password, so a seed that doesn't open is
            // the server's fault.
            let seed =
                stretched.unlock.open_seed(&sealed.sealed_seed).map_err(
                    |_| other("The server's copy of the account doesn't open"),
                )?;
            let account = StoredAccount {
                number,
                email: None,
                kdf: start.kdf,
                sealed_seed: sealed.sealed_seed,
                sealed_wallet_seed: sealed.sealed_wallet_seed,
            };
            let keys = Keys::new(seed);
            self.keep(&account, &keys).await?;
            Ok::<_, TaskError>((account, keys))
        };
        match signed_in.await {
            Ok((account, keys)) => self.unlocked(&account, keys).await,
            Err(e) => self.signed_out(e.view()),
        }
    }

    async fn recover(&self, account: String, code: String, password: String) {
        let task = SessionTask::Recover;
        let recovered = async {
            let number = parse_number(&account)?;
            let seed = BotSeed::from_recovery_code(&code).map_err(|e| {
                TaskError::Other(ErrorView::new(
                    ErrorKind::RecoveryCode,
                    e.to_string(),
                ))
            })?;
            validate_password(&password, &[]).map_err(|e| {
                TaskError::Other(ErrorView::new(
                    ErrorKind::Password,
                    e.to_string(),
                ))
            })?;
            let keys = Keys::new(seed);

            // The seed's account key proves the account is the code's.
            self.step(task, SessionStep::Contacting);
            let token = self.token_for(&keys).await.map_err(|e| match e {
                TaskError::Api(e) if e.bot_kind().is_some() =>
                    TaskError::Other(not_this_account()),
                e => e,
            })?;
            let found =
                self.bot.get::<BotAccount>("/account", Some(&token)).await?;
            if found.account != number {
                return Err(TaskError::Other(not_this_account()));
            }

            self.step(task, SessionStep::Stretching);
            let kdf = KdfParams::from_rng(&mut SysRng::new());
            let stretched = self.stretch(password, kdf.clone()).await?;
            let sealed_seed =
                stretched.unlock.seal_seed(&mut SysRng::new(), &keys.seed);

            // A wallet's seed was sealed under the forgotten password, so its
            // own recovery phrase restores it.
            self.step(task, SessionStep::Contacting);
            let request = SetPasswordRequest {
                kdf: kdf.clone(),
                auth_secret: stretched.auth,
                sealed_seed: sealed_seed.clone(),
                sealed_wallet_seed: None,
            };
            self.bot
                .put::<_, Empty>("/account/password", &request, Some(&token))
                .await?;
            let account = StoredAccount {
                number,
                email: found.email,
                kdf,
                sealed_seed,
                sealed_wallet_seed: None,
            };
            self.keep(&account, &keys).await?;
            Ok::<_, TaskError>((account, keys))
        };
        match recovered.await {
            Ok((account, keys)) => self.unlocked(&account, keys).await,
            Err(e) => self.signed_out(e.view()),
        }
    }

    // --- Lock and sign out --- //

    async fn unlock(&self, password: String) {
        let Some(account) = self.lock().account.clone() else {
            return;
        };
        let task = SessionTask::Unlock;
        self.step(task, SessionStep::Stretching);
        let stretched = match self.stretch(password, account.kdf.clone()).await
        {
            Ok(stretched) => stretched,
            Err(e) => return self.locked(account.number, Some(e.view())),
        };
        self.step(task, SessionStep::Unlocking);
        let Ok(seed) = stretched.unlock.open_seed(&account.sealed_seed) else {
            let error = ErrorView::new(ErrorKind::BadLogin, "Wrong password");
            return self.locked(account.number, Some(error));
        };
        let keys = Keys::new(seed);
        if let Err(e) = self.keep(&account, &keys).await {
            return self.locked(account.number, Some(e.view()));
        }
        self.unlocked(&account, keys).await;
    }

    async fn lock_account(&self) {
        let Some(number) = self.forget().map(|account| account.number) else {
            return;
        };
        self.locked(number, None);
        if let Err(e) =
            self.platform.store_secret(Self::SEED.into(), None).await
        {
            self.error(e.into());
        }
    }

    async fn sign_out(&self) {
        self.forget();
        self.lock().account = None;
        self.set_session(Session::SignedOut { error: None });
        // The device's identity goes too: it was the account's.
        let cleared = async {
            self.platform.clear().await?;
            let device = self.new_device().await?;
            self.lock().device = Some(device);
            Ok::<_, TaskError>(())
        };
        if let Err(e) = cleared.await {
            self.signed_out(e.view());
        }
    }

    // --- The password --- //

    async fn change_password(&self, current: String, password: String) {
        let set = |task: TaskView| {
            self.update(|state| {
                if let Some(account) = state.session.account_mut() {
                    account.password_change = Some(task);
                }
            });
        };
        let Some(account) = self.lock().account.clone() else {
            return;
        };
        set(TaskView::Working);
        let changed = async {
            let email =
                account.email.as_deref().into_iter().collect::<Vec<_>>();
            validate_password(&password, &email).map_err(|e| {
                TaskError::Other(ErrorView::new(
                    ErrorKind::Password,
                    e.to_string(),
                ))
            })?;
            let old = self.stretch(current, account.kdf.clone()).await?;
            let wrong = || {
                TaskError::Other(ErrorView::new(
                    ErrorKind::BadLogin,
                    "Wrong password",
                ))
            };
            let seed = old
                .unlock
                .open_seed(&account.sealed_seed)
                .map_err(|_| wrong())?;
            let wallet_seed = account
                .sealed_wallet_seed
                .as_ref()
                .map(|sealed| old.unlock.open_wallet_seed(sealed))
                .transpose()
                .map_err(|_| wrong())?;

            let kdf = KdfParams::from_rng(&mut SysRng::new());
            let new = self.stretch(password, kdf.clone()).await?;
            let rng = &mut SysRng::new();
            let sealed_seed = new.unlock.seal_seed(rng, &seed);
            let sealed_wallet_seed = wallet_seed.map(|wallet_seed| {
                new.unlock.seal_wallet_seed(rng, &wallet_seed)
            });
            let request = SetPasswordRequest {
                kdf: kdf.clone(),
                auth_secret: new.auth,
                sealed_seed: sealed_seed.clone(),
                sealed_wallet_seed: sealed_wallet_seed.clone(),
            };
            let token = self.token().await?;
            self.bot
                .put::<_, Empty>("/account/password", &request, Some(&token))
                .await?;
            let account = StoredAccount {
                kdf,
                sealed_seed,
                sealed_wallet_seed,
                ..account
            };
            self.keep(&account, &Keys::new(seed)).await?;
            Ok::<_, TaskError>(())
        };
        set(match changed.await {
            Ok(()) => TaskView::Done,
            Err(e) => TaskView::Failed { error: e.view() },
        });
    }

    // --- Helpers --- //

    /// Stretches `password` as `kdf` says, where it holds up no task, after
    /// checking that `kdf` costs what lexe.bot's stretch must.
    async fn stretch(
        &self,
        password: String,
        kdf: KdfParams,
    ) -> Result<Stretched, TaskError> {
        kdf.check().map_err(|e| other(&e.to_string()))?;
        let stretched = self
            .blocking(move || StretchedPassword::new(&password, &kdf))
            .await;
        let stretched = stretched.map_err(|e| other(&e.to_string()))?;
        Ok(Stretched {
            auth: stretched.derive_auth_secret(),
            unlock: stretched.derive_unlock_key(),
        })
    }

    /// A bearer token for `keys`, which aren't the client's yet.
    async fn token_for(&self, keys: &Keys) -> Result<String, TaskError> {
        let signed = auth_request(&keys.account, self.now_secs());
        let response = self
            .bot
            .post::<_, AuthResponse>("/auth", &signed, None)
            .await?;
        Ok(response.token)
    }

    /// The account is unlocked: reads it, then it is ready.
    async fn unlocked(&self, account: &StoredAccount, keys: Keys) {
        self.step(SessionTask::Unlock, SessionStep::Syncing);
        // TODO(ai): Open the replica, once records are signed.
        self.set_session(Session::Ready(self.open(account, keys)));
        self.ready();
    }

    fn step(&self, task: SessionTask, step: SessionStep) {
        self.set_session(Session::Working { task, step });
    }

    fn signed_out(&self, error: ErrorView) {
        self.set_session(Session::SignedOut { error: Some(error) });
    }

    fn locked(&self, number: AccountNumber, error: Option<ErrorView>) {
        self.set_session(Session::Locked { number, error });
    }

    /// Shows `error` for a moment.
    pub(super) fn error(&self, error: TaskError) {
        if let TaskError::Stopped = error {
            return;
        }
        let error = error.view();
        self.update(|state| state.error(error));
    }
}

fn parse_number(account: &str) -> Result<AccountNumber, TaskError> {
    account.parse().map_err(|_| {
        TaskError::Other(ErrorView::new(
            ErrorKind::AccountNumber,
            "Not a 10-digit account number",
        ))
    })
}

fn not_this_account() -> ErrorView {
    ErrorView::new(ErrorKind::RecoveryCode, "Not this account's recovery code")
}

fn other(message: &str) -> TaskError {
    TaskError::Other(ErrorView::new(ErrorKind::Other, message))
}
