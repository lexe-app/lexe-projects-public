//! The account's intents: signing up, in and out, locking and unlocking, the
//! password, and recovery. The password is stretched on the device, and the
//! server sees neither it nor the seed.

use std::time::Duration;

use lexe_bot_core::{
    api::{
        Account as BotAccount, AuthResponse, BotErrorKind, CloudSignup,
        CloudSponsorResponse, DeleteAccountRequest, Empty, HomeStatus,
        LoginFinishRequest, LoginFinishResponse, LoginStartRequest,
        LoginStartResponse, PutHomeRequest, SetPasswordRequest, SignedPayload,
        SignedRequest, SignupRequest, SignupResponse,
    },
    ids::{AccountNumber, HomeId},
    keys::{
        AuthSecret, BotSeed, KdfParams, SealedSeed, StretchedPassword,
        UnlockKey,
    },
    log::{Body, Home, HomeKind},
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
use serde::{Deserialize, Serialize};

use crate::{
    client::Session,
    intent::{Intent, Secret},
    keys::Keys,
    password::check_password,
    remote::{
        Ctx, StoredAccount, TaskError, Unlocked, auth_request, http::ApiError,
        sessions::MadeHome,
    },
    view::{
        AccountDeletion, EmailChange, ErrorKind, ErrorView, SessionStep,
        SessionTask,
    },
};

/// What a password stretched into.
struct Stretched {
    auth: AuthSecret,
    unlock: UnlockKey,
}

/// A sign-up begun on this device, as it keeps it until the sign-up
/// completes: what sending it again takes, its seed sealed under the
/// password, as the server keeps it too.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct UnfinishedSignUp {
    kdf: KdfParams,
    sealed_seed: SealedSeed,
    home: HomeId,
    email: Option<String>,
    invite: Option<String>,
}

impl Ctx {
    const CLOUD_HOME_NAME: &str = "Cloud";
    const SIGN_UP: &str = "sign-up";
    /// How many times a request that signs a lexe.cloud user up is tried
    /// while another for the same user is under way, and how long apart.
    const SIGNUP_TRIES: u32 = 5;
    const SIGNUP_RETRY: Duration = match cfg!(test) {
        true => Duration::from_millis(10),
        false => Duration::from_secs(3),
    };

    pub(super) async fn account(&self, intent: Intent) {
        // Without the lease, a client does nothing but ask for it; one that
        // couldn't read what the device keeps does nothing.
        let (held, started) = {
            let shared = self.lock();
            (shared.lease.is_some(), shared.device.is_some())
        };
        match intent {
            Intent::UseHere if !held => return self.use_here().await,
            _ if !held || !started => return,
            _ => (),
        }
        match intent {
            Intent::SignUp {
                password,
                email,
                invite,
            } => self.sign_up(password, email, invite).await,
            Intent::SignIn { name, password } =>
                self.sign_in(name, password).await,
            Intent::Recover { code, password } =>
                self.recover(code, password).await,
            Intent::Unlock { password } => self.unlock(password).await,
            Intent::Lock => self.lock_account().await,
            Intent::SignOut => self.sign_out().await,
            Intent::ChangePassword { current, password } =>
                self.change_password(current, password).await,
            Intent::DeleteAccount { password } =>
                self.delete_account(password).await,
            Intent::SetEmail { .. }
            | Intent::ConfirmEmail { .. }
            | Intent::RemoveEmail => self.refuse_email_change(),
            Intent::DiscardSignUp => {
                if let Err(e) = self.keep_sign_up(None).await {
                    self.error(e);
                }
            }
            _ => (),
        }
    }

    // --- Sign up and in --- //

    async fn sign_up(
        &self,
        password: Secret,
        email: Option<String>,
        invite: Option<String>,
    ) {
        let epoch = self.begin().await;
        let task = SessionTask::SignUp;
        let signed_up = async {
            if email.is_some() {
                return Err(TaskError::Other(no_email(ErrorKind::Email)));
            }
            self.clear_leftover().await?;
            let unfinished = self.load_sign_up().await?;
            self.step(epoch, task, SessionStep::Stretching);
            let (keys, stretched, unfinished, repeated) = match unfinished {
                // The sign-up this device began, under the same password.
                Some(unfinished) => {
                    let kdf = unfinished.kdf.clone();
                    let stretched = self.stretch(password, kdf).await?;
                    let seed =
                        stretched.unlock.open_seed(&unfinished.sealed_seed);
                    let seed = seed.map_err(|_| {
                        let message = "Not the password of the sign-up this \
                                       device began";
                        TaskError::Other(ErrorView::new(
                            ErrorKind::BadLogin,
                            message,
                        ))
                    })?;
                    (Keys::new(seed), stretched, unfinished, true)
                }
                None => {
                    check_password(password.expose(), email.as_deref())
                        .map_err(TaskError::Other)?;
                    let keys = Keys::from_rng(&mut SysRng::new());
                    let kdf = KdfParams::from_rng(&mut SysRng::new());
                    let stretched = self.stretch(password, kdf.clone()).await?;
                    let rng = &mut SysRng::new();
                    let unfinished = UnfinishedSignUp {
                        kdf,
                        sealed_seed: stretched
                            .unlock
                            .seal_seed(rng, &keys.seed),
                        home: HomeId::from_rng(rng),
                        email,
                        invite,
                    };
                    // Kept before it is sent, so that a lost answer loses
                    // nothing.
                    self.keep_sign_up(Some(&unfinished)).await?;
                    (keys, stretched, unfinished, false)
                }
            };

            // A sign-up repeated may have gone through already: the account
            // key then has its account.
            self.step(epoch, task, SessionStep::Contacting);
            let found = match repeated {
                true => self.own_account(&keys).await?,
                false => None,
            };
            let number = match found {
                Some(number) => number,
                None => {
                    let auth = stretched.auth;
                    self.post_sign_up(&keys, &unfinished, auth).await?
                }
            };
            // Kept first, so that whatever is lost after, this device can
            // write the home's record again.
            let made = MadeHome {
                account: number,
                home: unfinished.home,
            };
            self.keep_json(Self::MADE_HOME, Some(&made)).await?;
            let account = StoredAccount {
                number,
                email: unfinished.email,
                kdf: unfinished.kdf,
                sealed_seed: unfinished.sealed_seed,
                sealed_wallet_seed: None,
            };
            self.keep(epoch, &account, &keys).await?;
            self.keep_sign_up(None).await?;
            Ok::<_, TaskError>((account, keys, unfinished.home))
        };
        let opened = async {
            let (account, keys, home) = signed_up.await?;
            let code = keys.seed.recovery_code();
            let code = Secret::new(code.expose_secret().clone());
            Ok::<_, TaskError>((self.open(&account, keys, epoch)?, code, home))
        };
        let (mut account, code, home) = match opened.await {
            Ok(opened) => opened,
            Err(TaskError::Stopped) => return,
            Err(e) => {
                // A request refused for a bad invite, or as malformed, made
                // no account and never will, so the next sign-up is another.
                // After any other answer, the account may yet be made from
                // it, so its seed is kept.
                let refused = match &e {
                    TaskError::Api(e) => matches!(
                        e.bot_kind(),
                        Some(
                            BotErrorKind::InviteRequired
                                | BotErrorKind::Rejection
                                | BotErrorKind::BadSignedRequest
                        )
                    ),
                    _ => false,
                };
                if refused && let Err(e) = self.keep_sign_up(None).await {
                    self.error(e);
                }
                return self.signed_out(epoch, e.view());
            }
        };

        // The account starts with its cloud home, which the outbox adds to
        // the log once it syncs.
        let record = Self::cloud_home_record(&account.keys, home);
        let now = self.platform.now_ms();
        account
            .state
            .write(now, record, &account.keys)
            .expect("A home record seals");
        let me = self.with_me(Some(Unlocked::of(&account)));
        if !self.set_session_in(epoch, Session::RecoveryCode { code, account })
        {
            return;
        }
        if let Err(e) = me.register_cloud_home(home).await {
            me.error(e);
        }
        me.ready();
    }

    /// Asks the server for the account of `keys`, sending the sign-up again,
    /// with fresh times, if it has none: gives its number.
    async fn post_sign_up(
        &self,
        keys: &Keys,
        unfinished: &UnfinishedSignUp,
        auth_secret: AuthSecret,
    ) -> Result<AccountNumber, TaskError> {
        let grant = self.cloud_grant(keys).await?;
        let now = self.now_secs();
        let signup = SignupRequest {
            pk: *keys.account.public_key(),
            issued_at: now,
            agent_pk: *keys.agent.derive_agent_key_pair().public_key(),
            kdf: unfinished.kdf.clone(),
            auth_secret,
            sealed_seed: unfinished.sealed_seed.clone(),
            // No code proves the address yet.
            email: None,
            cloud: Some(CloudSignup {
                home: unfinished.home,
                grant,
            }),
            invite: unfinished.invite.clone(),
        };
        let signed =
            SignedRequest::sign(&keys.account, &SignedPayload::Signup(signup));
        let posted = self.while_signup_pending(|| {
            self.bot.post::<_, SignupResponse>("/signup", &signed, None)
        });
        match posted.await {
            Ok(response) => Ok(response.account),
            // It went through before, its answer lost, if the account key
            // has the account; else another key has the desktop.
            Err(e) if e.bot_kind() == Some(BotErrorKind::AccountExists) =>
                self.own_account(keys).await?.ok_or(TaskError::Api(e)),
            Err(e) => Err(e.into()),
        }
    }

    /// What `request` answers, tried up to [`Self::SIGNUP_TRIES`] times
    /// while another request signs the same lexe.cloud user up.
    pub(super) async fn while_signup_pending<T, F>(
        &self,
        request: impl Fn() -> F,
    ) -> Result<T, ApiError>
    where
        F: Future<Output = Result<T, ApiError>>,
    {
        let mut tries = 1;
        loop {
            let answer = request().await;
            let pending = answer.as_ref().is_err_and(|e| {
                e.bot_kind() == Some(BotErrorKind::SignupPending)
            });
            if !pending || tries == Self::SIGNUP_TRIES {
                return answer;
            }
            tries += 1;
            self.platform.sleep(Self::SIGNUP_RETRY).await;
        }
    }

    /// lexe.cloud's grant, signed by the lexe.cloud user of `keys`, that
    /// lets lexe.bot's sponsor sign that user up: at sign-up, or to make the
    /// cloud home a computer again.
    pub(super) async fn cloud_grant(
        &self,
        keys: &Keys,
    ) -> Result<CloudSignedRequest, TaskError> {
        let sponsor = self
            .bot
            .get::<CloudSponsorResponse>("/cloud/sponsor", None)
            .await?;
        let user_key = keys.root.derive_user_key_pair();
        let grant = CloudPayload::SponsorGrant(SponsorGrant {
            user_pk: UserPk::from(*user_key.public_key()),
            issued_at: self.now_secs(),
            sponsor_pk: sponsor.sponsor_pk,
        });
        Ok(CloudSignedRequest::sign(&user_key, &grant))
    }

    /// The number of the account `keys` sign for, if the server has one.
    async fn own_account(
        &self,
        keys: &Keys,
    ) -> Result<Option<AccountNumber>, TaskError> {
        let token = match self.token_for(keys).await {
            Ok(token) => token,
            Err(TaskError::Api(e))
                if e.bot_kind() == Some(BotErrorKind::NotFound) =>
                return Ok(None),
            Err(e) => return Err(e),
        };
        let found = self.bot.get::<BotAccount>("/account", Some(&token));
        Ok(Some(found.await?.account))
    }

    /// The sign-up this device began and hasn't finished, if any.
    pub(super) async fn load_sign_up(
        &self,
    ) -> Result<Option<UnfinishedSignUp>, TaskError> {
        let kept = self.platform.load(Self::SIGN_UP.into()).await?;
        let kept = kept.map(|json| serde_json::from_slice(&json)).transpose();
        kept.map_err(|e| TaskError::storage(e.to_string()))
    }

    /// Keeps `unfinished`, or with `None` forgets the sign-up, and shows
    /// which.
    pub(super) async fn keep_sign_up(
        &self,
        unfinished: Option<&UnfinishedSignUp>,
    ) -> Result<(), TaskError> {
        let json =
            unfinished.map(|u| serde_json::to_vec(u).expect("Serializes"));
        let some = json.is_some();
        self.platform.store(Self::SIGN_UP.into(), json).await?;
        self.update(|state| state.sign_up_unfinished = some);
        Ok(())
    }

    /// The `home` record of the account's cloud home `home`.
    pub(super) fn cloud_home_record(keys: &Keys, home: HomeId) -> Body {
        Body::Home(Home {
            home,
            home_kind: HomeKind::Cloud,
            name: Self::CLOUD_HOME_NAME.to_owned(),
            pk: *keys.agent.derive_home_key(&home).public_key(),
            retired: false,
        })
    }

    /// Tells the server of the cloud home that signing up created.
    async fn register_cloud_home(&self, home: HomeId) -> Result<(), TaskError> {
        let token = self.token().await?;
        let request = PutHomeRequest {
            kind: HomeKind::Cloud,
            name: Self::CLOUD_HOME_NAME.to_owned(),
        };
        let path = format!("/homes/{home}");
        self.bot
            .put::<_, HomeStatus>(&path, &request, Some(&token))
            .await?;
        Ok(())
    }

    async fn sign_in(&self, name: String, password: Secret) {
        let epoch = self.begin().await;
        let task = SessionTask::SignIn;
        let signed_in = async {
            if name.contains('@') {
                return Err(TaskError::Other(no_email(
                    ErrorKind::AccountNumber,
                )));
            }
            self.clear_leftover().await?;
            let number = parse_number(&name)?;
            self.step(epoch, task, SessionStep::Contacting);
            let request = LoginStartRequest::Account(number);
            let start = self
                .bot
                .post::<_, LoginStartResponse>("/login/start", &request, None)
                .await?;

            self.step(epoch, task, SessionStep::Stretching);
            let stretched = self.stretch(password, start.kdf.clone()).await?;

            // Proving the password to the server, then opening the seed.
            self.step(epoch, task, SessionStep::Unlocking);
            let request = LoginFinishRequest::Account {
                account: number,
                auth_secret: stretched.auth,
            };
            let sealed = self
                .bot
                .post::<_, LoginFinishResponse>("/login/finish", &request, None)
                .await?;

            // The server took the password, so a seed that doesn't open is
            // the server's fault.
            let seed = stretched
                .unlock
                .open_seed(&sealed.sealed_seed)
                .map_err(|_| {
                    TaskError::other(
                        "The server's copy of the account doesn't open",
                    )
                })?;
            let account = StoredAccount {
                number,
                email: None,
                kdf: start.kdf,
                sealed_seed: sealed.sealed_seed,
                sealed_wallet_seed: sealed.sealed_wallet_seed,
            };
            let keys = Keys::new(seed);
            self.keep(epoch, &account, &keys).await?;
            Ok::<_, TaskError>((account, keys))
        };
        match signed_in.await {
            Ok((account, keys)) =>
                self.unlocked(epoch, task, &account, keys).await,
            Err(e) => self.signed_out(epoch, e.view()),
        }
    }

    async fn recover(&self, code: Secret, password: Secret) {
        let epoch = self.begin().await;
        let task = SessionTask::Recover;
        let recovered = async {
            self.clear_leftover().await?;
            let seed =
                BotSeed::from_recovery_code(code.expose()).map_err(|e| {
                    TaskError::Other(ErrorView::new(
                        ErrorKind::RecoveryCode,
                        e.to_string(),
                    ))
                })?;
            check_password(password.expose(), None)
                .map_err(TaskError::Other)?;
            let keys = Keys::new(seed);

            // The seed's account key proves the account, whose number the
            // server then tells.
            self.step(epoch, task, SessionStep::Contacting);
            let token = self.token_for(&keys).await.map_err(|e| match e {
                TaskError::Api(e)
                    if e.bot_kind() == Some(BotErrorKind::NotFound) =>
                    TaskError::Other(ErrorView::new(
                        ErrorKind::RecoveryCode,
                        "No account has this recovery code",
                    )),
                e => e,
            })?;
            let found =
                self.bot.get::<BotAccount>("/account", Some(&token)).await?;
            let number = found.account;

            self.step(epoch, task, SessionStep::Stretching);
            let kdf = KdfParams::from_rng(&mut SysRng::new());
            let stretched = self.stretch(password, kdf.clone()).await?;
            let sealed_seed =
                stretched.unlock.seal_seed(&mut SysRng::new(), &keys.seed);

            // A wallet's seed was sealed under the forgotten password, so its
            // own recovery phrase restores it.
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
            self.keep(epoch, &account, &keys).await?;
            Ok::<_, TaskError>((account, keys))
        };
        match recovered.await {
            Ok((account, keys)) =>
                self.unlocked(epoch, task, &account, keys).await,
            Err(e) => self.signed_out(epoch, e.view()),
        }
    }

    // --- Lock and sign out --- //

    async fn unlock(&self, password: Secret) {
        let epoch = self.begin().await;
        let Some(account) = self.lock().account.clone() else {
            return;
        };
        let number = account.number;
        let task = SessionTask::Unlock;
        let unlocked = async {
            self.step(epoch, task, SessionStep::Stretching);
            let stretched = self.stretch(password, account.kdf.clone()).await?;
            self.step(epoch, task, SessionStep::Unlocking);
            let seed = stretched
                .unlock
                .open_seed(&account.sealed_seed)
                .map_err(|_| {
                    let error =
                        ErrorView::new(ErrorKind::BadLogin, "Wrong password");
                    TaskError::Other(error)
                })?;
            let keys = Keys::new(seed);
            self.keep(epoch, &account, &keys).await?;
            Ok::<_, TaskError>(keys)
        };
        match unlocked.await {
            Ok(keys) => self.unlocked(epoch, task, &account, keys).await,
            Err(TaskError::Stopped) => (),
            Err(e) => self.locked(epoch, number, Some(e.view())),
        }
    }

    /// Locks the account: its seed is gone before it shows as locked.
    async fn lock_account(&self) {
        let Some(account) = self.end_session().await else {
            return;
        };
        let deleted = self.platform.store_secret(Self::SEED.into(), None);
        let error = deleted.await.err().map(|e| TaskError::from(e).view());
        self.set_session(Session::Locked {
            number: account.number,
            error,
        });
    }

    /// Signs out once the device forgets the account, and its own identity,
    /// which was the account's: meanwhile the session is working on it, so
    /// nothing is sent. One that fails says why, and the next sign-up,
    /// sign-in or recovery clears again first.
    async fn sign_out(&self) {
        self.set_session(Session::Working {
            task: SessionTask::SignOut,
            step: SessionStep::Clearing,
        });
        let error = self.forget_account().await.err().map(|e| e.view());
        self.set_session(Session::SignedOut { error });
    }

    /// Forgets the deleted account of the session that `epoch` names, as
    /// signing out does, then signs out with `notice`. Does nothing if that
    /// session ended: the account was forgotten already, or a lock or a
    /// sign-out ended it, and the next session learns of the deletion itself.
    pub(super) async fn forget_deleted(&self, epoch: u64, notice: ErrorView) {
        if self.lock().epoch != epoch {
            return;
        }
        if let Err(e) = self.forget_account().await {
            tracing::warn!("Couldn't clear the deleted account: {e}");
        }
        let error = Some(notice);
        self.set_session(Session::SignedOut { error });
    }

    /// Ends the session, and forgets the account and the device's own
    /// identity, which was the account's.
    async fn forget_account(&self) -> Result<(), TaskError> {
        self.end_session().await;
        let cleared = self.clear_device().await;
        self.lock().account = None;
        cleared
    }

    // --- The password --- //

    async fn change_password(&self, current: Secret, password: Secret) {
        let (Some(account), Some(me)) = ({
            let shared = self.lock();
            (shared.account.clone(), shared.unlocked.clone())
        }) else {
            return;
        };
        let epoch = me.epoch;
        let ctx = self.with_me(Some(me));
        ctx.update_account(|account| account.changing_password = true);
        let changed = async {
            check_password(password.expose(), account.email.as_deref())
                .map_err(TaskError::Other)?;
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
            let token = ctx.token().await?;
            ctx.bot
                .put::<_, Empty>("/account/password", &request, Some(&token))
                .await?;
            // The account as the server now has it, and the seed unless the
            // device locked meanwhile.
            let account = StoredAccount {
                kdf,
                sealed_seed,
                sealed_wallet_seed,
                ..account
            };
            self.keep_account(&account).await?;
            self.keep_seed(epoch, &Keys::new(seed)).await?;
            Ok::<_, TaskError>(())
        };
        let error = changed.await.err().map(|e| e.view());
        self.update(|state| state.password_changed(error));
    }

    // --- Deleting the account --- //

    /// Deletes the account, once lexe.bot takes its password, then forgets
    /// it as signing out does. A refusal, or no answer, leaves it as it was.
    async fn delete_account(&self, password: Secret) {
        let Some(me) = self.lock().unlocked.clone() else {
            return;
        };
        let epoch = me.epoch;
        let ctx = self.with_me(Some(me));
        let deleted = async {
            // The account's kdf, as lexe.bot has it now: another device may
            // have changed the password.
            let number = ctx.read_account(|account| account.number)?;
            let request = LoginStartRequest::Account(number);
            let start = ctx
                .bot
                .post::<_, LoginStartResponse>("/login/start", &request, None)
                .await?;
            let stretched = ctx.stretch(password, start.kdf).await?;

            // A lock or a sign-out since stops it before it asks.
            ctx.check_current()?;
            let deleting = Some(AccountDeletion::Deleting);
            ctx.update_account(|account| account.deletion = deleting);
            let token = ctx.token().await?;
            let request = DeleteAccountRequest {
                auth_secret: stretched.auth,
            };
            ctx.bot
                .post::<_, Empty>("/account/delete", &request, Some(&token))
                .await?;
            Ok::<_, TaskError>(())
        };

        let error = match deleted.await {
            Ok(()) => None,
            Err(TaskError::Api(e)) => match e.bot_kind() {
                // Deleted already, as when an answer was lost: done.
                Some(BotErrorKind::AccountDeleted) => None,
                Some(BotErrorKind::BadLogin) =>
                    Some(ErrorView::new(ErrorKind::BadLogin, "Wrong password")),
                Some(BotErrorKind::PaymentPending) =>
                    Some(ErrorView::payment_pending()),
                _ => Some(e.view()),
            },
            Err(TaskError::Stopped) => return,
            Err(e) => Some(e.view()),
        };
        match error {
            None => {
                let notice = ErrorView::account_deleted_here();
                self.forget_deleted(epoch, notice).await
            }
            Some(error) => {
                let refused = Some(AccountDeletion::Refused { error });
                ctx.update_account(|account| account.deletion = refused);
            }
        }
    }

    /// Refuses a change to the account's email, which this client can't
    /// make yet.
    fn refuse_email_change(&self) {
        let Some(me) = self.lock().unlocked.clone() else {
            return;
        };
        let error = no_email(ErrorKind::Email);
        let refused = Some(EmailChange::Refused { error });
        let ctx = self.with_me(Some(me));
        ctx.update_account(|account| account.email_change = refused);
    }

    // --- Helpers --- //

    /// Clears what a sign-out whose clear failed left on the device: the
    /// account it signed out of, with its replica and outbox. Signing up, in
    /// or recovering runs this before keeping anything, so that no account
    /// is kept over another's.
    async fn clear_leftover(&self) -> Result<(), TaskError> {
        // A failed clear keeps every value, so an account record kept while
        // the client is signed out says one failed.
        let signed_out = self.lock().account.is_none();
        if signed_out
            && self.platform.load(Self::ACCOUNT.into()).await?.is_some()
        {
            self.clear_device().await?;
        }
        Ok(())
    }

    /// Stretches `password` as `kdf` says, where it holds up no task, after
    /// checking that `kdf` costs what lexe.bot's stretch must.
    async fn stretch(
        &self,
        password: Secret,
        kdf: KdfParams,
    ) -> Result<Stretched, TaskError> {
        kdf.check().map_err(|e| TaskError::other(&e.to_string()))?;
        let stretched = self
            .blocking(move || StretchedPassword::new(password.expose(), &kdf))
            .await?;
        let stretched =
            stretched.map_err(|e| TaskError::other(&e.to_string()))?;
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

    /// `task`, the attempt `epoch` names, unlocked the account: reads it,
    /// then it is ready.
    async fn unlocked(
        &self,
        epoch: u64,
        task: SessionTask,
        account: &StoredAccount,
        keys: Keys,
    ) {
        self.step(epoch, task, SessionStep::Syncing);
        self.unlock_with(account, keys, epoch).await;
    }

    // The attempt `epoch` names shows where it is, unless it was overtaken.

    fn step(&self, epoch: u64, task: SessionTask, step: SessionStep) {
        self.set_session_in(epoch, Session::Working { task, step });
    }

    fn signed_out(&self, epoch: u64, error: ErrorView) {
        let error = Some(error);
        self.set_session_in(epoch, Session::SignedOut { error });
    }

    fn locked(
        &self,
        epoch: u64,
        number: AccountNumber,
        error: Option<ErrorView>,
    ) {
        self.set_session_in(epoch, Session::Locked { number, error });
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

/// An email refused, as an error of `kind`, until lexe.bot mails codes.
fn no_email(kind: ErrorKind) -> ErrorView {
    ErrorView::new(kind, "This server doesn't take an email yet")
}
