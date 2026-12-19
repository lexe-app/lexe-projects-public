//! The account's intents: signing up, in and out, locking and unlocking, the
//! password, and recovery. The password is stretched on the device, and the
//! server sees neither it nor the seed.

use std::{
    collections::BTreeSet, mem, ops::Deref, pin::pin, sync::Arc, time::Duration,
};

use futures_util::future;
use lexe_bot_core::{
    api::{
        Account as BotAccount, AuthResponse, BotErrorKind, CloudSignup,
        CloudSponsorResponse, DeleteAccountRequest, EmailRequest, Empty,
        FlowResponse, HomeStatus, LinkRequest, LinkResponse, LoginCodeRequest,
        LoginFinishRequest, LoginFinishResponse, LoginStartRequest,
        LoginStartResponse, MailedCode, PasswordProof, PasswordResponse,
        PutHomeRequest, RecoverStartRequest, RecoverStartResponse,
        RecoveryPair, RemoveEmailRequest, Renewal, ResetRequest, ResetResponse,
        ResetStartRequest, SetEmailRequest, SetPasswordRequest,
        SetRecoveryRequest, SignedPayload, SignedRequest, SignupCodeRequest,
        SignupCodeResponse, SignupRequest, SignupResponse, WaitlistJoinRequest,
    },
    ids::{AccountNumber, HomeId},
    keys::{
        AuthSecret, BotSeed, KdfParams, RecoveryCode, SealedRecoveryCode,
        SealedSeed, StretchedPassword, UnlockKey, WrongPassword,
    },
    log::{Body, Home, HomeKind, Request},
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
use serde_json::Map;

use crate::{
    client::{Account, Session},
    email::check_email,
    intent::{Intent, Secret},
    keys::Keys,
    password::check_password,
    remote::{
        Ctx, Job, StoredAccount, TaskError, Unlocked, auth_request,
        http::ApiError, sessions::MadeHome,
    },
    view::{
        AccountDeletion, CodeTask, EmailChange, ErrorKind, ErrorView, LinkView,
        RecoveryChange, RenewalView, SessionStep, SessionTask, SignupPolicy,
    },
};

/// What a password stretched into, from which its auth secret and its
/// unlock key derive.
struct Stretched(StretchedPassword);

#[cfg(test)]
thread_local! {
    /// How many stretched passwords are held on this thread, which a test
    /// checks to prove that each is dropped.
    pub(super) static STRETCHED: std::cell::Cell<i64> =
        const { std::cell::Cell::new(0) };
}

impl Stretched {
    fn new(stretched: StretchedPassword) -> Self {
        #[cfg(test)]
        STRETCHED.with(|held| held.set(held.get() + 1));
        Self(stretched)
    }

    fn auth(&self) -> AuthSecret {
        self.0.derive_auth_secret()
    }

    fn unlock(&self) -> UnlockKey {
        self.0.derive_unlock_key()
    }
}

#[cfg(test)]
impl Drop for Stretched {
    fn drop(&mut self) {
        STRETCHED.with(|held| held.set(held.get() - 1));
    }
}

/// A sign-up or a reset ready to send: its keys, its recovery code, its
/// password stretched, and what the device keeps of it.
struct SignUpAttempt {
    keys: Keys,
    code: RecoveryCode,
    stretched: Stretched,
    unfinished: UnfinishedSignUp,
    /// The sign-up or reset this device began, which may have gone through.
    repeated: bool,
}

impl SignUpAttempt {
    /// What the server keeps to find and open the seed by the code.
    fn recovery(&self) -> RecoveryPair {
        RecoveryPair::new(&mut SysRng::new(), &self.code, &self.keys.seed)
    }
}

/// A sign-up or a sign-in by email, awaiting the code mailed to `email`.
/// What the password stretched into is held here, in memory alone, until
/// the code is entered or given up on, or the attempt `epoch` names ends.
pub(super) struct AwaitingCode {
    epoch: u64,
    email: String,
    /// The server's answer to the last request for a code.
    mailed: FlowResponse,
    /// When that answer came.
    mailed_at: u64,
    /// The months of the plan that a sign-up's invite comps, as the server
    /// last said: 0 for none, as for a sign-in.
    invite_months: u32,
    attempt: CodeAttempt,
}

enum CodeAttempt {
    SignUp(Box<SignUpAttempt>),
    SignIn {
        kdf: KdfParams,
        stretched: Stretched,
    },
    /// Taken up again by `resume_code`, with no password, which the next
    /// entry takes, making the attempt one of the two above.
    Resumed {
        task: CodeTask,
        invite: Option<String>,
    },
}

impl CodeAttempt {
    /// A sign-in taken up again, whose password lexe.bot refused: it asks
    /// for the password again.
    fn sign_in_without_password() -> Self {
        Self::Resumed {
            task: CodeTask::SignIn,
            invite: None,
        }
    }

    fn task(&self) -> CodeTask {
        match self {
            Self::SignUp(_) => CodeTask::SignUp,
            Self::SignIn { .. } => CodeTask::SignIn,
            Self::Resumed { task, .. } => *task,
        }
    }

    /// A sign-up's invite.
    fn invite(&self) -> Option<String> {
        match self {
            Self::SignUp(attempt) => attempt.unfinished.invite.clone(),
            Self::SignIn { .. } => None,
            Self::Resumed { invite, .. } => invite.clone(),
        }
    }
}

/// The new email that a `set_email` mailed a code to, with the server's
/// answer.
pub(super) struct EmailFlow {
    email: String,
    mailed: FlowResponse,
}

/// The request that sends a new recovery code, held in memory only.
pub(super) struct NewRecovery {
    request: SetRecoveryRequest,
    /// A send of it went unanswered, so lexe.bot may have taken it, and
    /// any later failure says so.
    maybe_taken: bool,
}

/// A sign-up begun on this device, as it keeps it until the sign-up
/// completes: what sending it again takes, its seed sealed under the
/// password, as the server keeps it too, and its recovery code likewise, so
/// that a sign-up that went through shows the code the server has. A reset
/// is kept likewise, with no invite.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct UnfinishedSignUp {
    kdf: KdfParams,
    sealed_seed: SealedSeed,
    sealed_code: SealedRecoveryCode,
    home: HomeId,
    invite: Option<String>,
}

impl UnfinishedSignUp {
    /// Its seed and recovery code, if `stretched` is its password's.
    fn open(
        &self,
        stretched: &Stretched,
    ) -> Result<(BotSeed, RecoveryCode), WrongPassword> {
        let unlock = stretched.unlock();
        let seed = unlock.open_seed(&self.sealed_seed)?;
        let code = unlock.open_recovery_code(&self.sealed_code)?;
        Ok((seed, code))
    }
}

/// A bearer token for keys that aren't the client's yet, which a sign-in,
/// sign-up or recovery uses for a request or two. Once it is dropped, on
/// any path out, lexe.bot is asked to end it, apart: the session that
/// follows mints its own.
struct ScopedToken<'a> {
    ctx: &'a Ctx,
    token: String,
}

impl Deref for ScopedToken<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.token
    }
}

impl Drop for ScopedToken<'_> {
    fn drop(&mut self) {
        self.ctx.spawn_end_token(mem::take(&mut self.token));
    }
}

impl Ctx {
    const CLOUD_HOME_NAME: &str = "Cloud";
    const SIGN_UP: &str = "sign-up";
    const RESET: &str = "reset";
    /// How many times a request that signs a lexe.cloud user up is tried
    /// while another for the same user is under way, and how long apart.
    const SIGNUP_TRIES: u32 = 5;
    const SIGNUP_RETRY: Duration = match cfg!(test) {
        true => Duration::from_millis(10),
        false => Duration::from_secs(3),
    };
    /// How long deleting the account waits for the homes to disconnect its
    /// connections, and how often it looks.
    const DISCONNECT_WAIT: Duration = match cfg!(test) {
        true => Duration::from_millis(500),
        false => Duration::from_secs(60),
    };
    const DISCONNECT_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(10),
        false => Duration::from_secs(1),
    };
    /// How long [`Self::end_token`] waits for lexe.bot.
    const END_TOKEN_WAIT: Duration = match cfg!(test) {
        true => Duration::from_millis(50),
        false => Duration::from_secs(3),
    };

    pub(super) async fn account(&self, intent: Intent) {
        // Without the lease, a client does nothing but ask for it; one that
        // couldn't read what the device keeps does nothing but reset it.
        let (held, started, unreadable) = {
            let shared = self.lock();
            let held = shared.lease.is_some();
            (held, shared.device.is_some(), shared.unreadable)
        };
        match intent {
            Intent::UseHere if !held => return self.use_here().await,
            Intent::ResetDevice if held && unreadable =>
                return self.reset_device().await,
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
            Intent::EnterCode { code, password } =>
                self.enter_code(code, password).await,
            Intent::ResendCode { password } => self.resend_code(password).await,
            Intent::ResumeCode {
                task,
                flow,
                email,
                mail_kept,
                invite,
                invite_months,
                mailed_at,
            } => {
                let mailed = FlowResponse {
                    flow: flow.expose().to_owned(),
                    mail_kept,
                };
                let attempt = CodeAttempt::Resumed { task, invite };
                self.resume_code(
                    email,
                    mailed,
                    mailed_at,
                    invite_months,
                    attempt,
                )
                .await
            }
            Intent::CancelCode => self.cancel_code(),
            Intent::Unlock { password } => self.unlock(password).await,
            Intent::Lock => self.lock_account().await,
            Intent::KeepUnlocked { keep } => self.keep_unlocked(keep).await,
            Intent::SetFileCache { size } => {
                let kept = self.keep_json(Self::FILE_CACHE, Some(&size)).await;
                if let Err(e) = kept {
                    self.error(e);
                }
            }
            Intent::ConsentToModels => self.consent_to_models().await,
            Intent::SignOut => self.sign_out().await,
            Intent::ChangePassword { current, password } =>
                self.change_password(current, password).await,
            Intent::ReplaceRecoveryCode { password } =>
                self.replace_recovery_code(password).await,
            Intent::RecoveryCodeSaved => self.send_recovery_code().await,
            Intent::CancelRecoveryCode => self.lock().new_recovery = None,
            Intent::DeleteAccount { password } =>
                self.delete_account(password).await,
            Intent::SetEmail { email } => self.set_email(email).await,
            Intent::ConfirmEmail { code, password } =>
                self.confirm_email(code, password).await,
            Intent::ResendEmailCode => self.resend_email_code().await,
            Intent::RemoveEmail { password } =>
                self.remove_email(password).await,
            Intent::DiscardSignUp => {
                if let Err(e) = self.keep_sign_up(None).await {
                    self.error(e);
                }
            }
            _ => (),
        }
    }

    // --- Sign up and in --- //

    /// Signs up: at once, or with an email once the code mailed there is
    /// entered. A sign-up this device began and didn't finish is sent
    /// again, under the same password; if it went through, its account is
    /// done, with no code.
    async fn sign_up(
        &self,
        password: Secret,
        email: Option<String>,
        invite: Option<String>,
    ) {
        let epoch = self.begin().await;
        let prepared = async {
            let email =
                email.map(|email| check_email(&email, ErrorKind::Email));
            let email = email.transpose().map_err(TaskError::Other)?;
            self.clear_leftover().await?;
            let attempt = self
                .prepare_sign_up(epoch, password, email.as_deref(), invite)
                .await?;
            // A sign-up repeated may have gone through already: the account
            // key then has its account.
            self.step(epoch, SessionTask::SignUp, SessionStep::Contacting);
            let found = match attempt.repeated {
                true => self.own_account(&attempt.keys).await?,
                false => None,
            };
            Ok::<_, TaskError>((attempt, email, found))
        };
        let (attempt, email, found) = match prepared.await {
            Ok(prepared) => prepared,
            Err(e) => return self.sign_up_failed(epoch, e).await,
        };

        match (found, email) {
            (Some(found), _) =>
                self.signed_up(epoch, attempt, found.account, found.email)
                    .await,
            (None, None) => match self.post_sign_up(&attempt, None).await {
                Ok(number) =>
                    self.signed_up(epoch, attempt, number, None).await,
                Err(e) => self.sign_up_failed(epoch, e).await,
            },
            (None, Some(email)) => {
                let request = SignupCodeRequest {
                    email: email.clone(),
                    invite: attempt.unfinished.invite.clone(),
                    flow: None,
                };
                let mailed = self
                    .bot
                    .post::<_, SignupCodeResponse>(
                        "/signup/code",
                        &request,
                        None,
                    )
                    .await;
                match mailed {
                    Ok(mailed) => self.await_code(
                        AwaitingCode {
                            epoch,
                            email,
                            mailed: mailed.mailed,
                            mailed_at: self.platform.now_ms(),
                            invite_months: mailed.invite_months,
                            attempt: CodeAttempt::SignUp(Box::new(attempt)),
                        },
                        None,
                    ),
                    Err(e) => {
                        let e = TaskError::in_field(e, ErrorKind::Email);
                        self.sign_up_failed(epoch, e).await
                    }
                }
            }
        }
    }

    /// The sign-up to send: the one this device began, under the same
    /// password, or a new one.
    async fn prepare_sign_up(
        &self,
        epoch: u64,
        password: Secret,
        email: Option<&str>,
        invite: Option<String>,
    ) -> Result<SignUpAttempt, TaskError> {
        let unfinished = self.load_sign_up().await?;
        self.step(epoch, SessionTask::SignUp, SessionStep::Stretching);
        if let Some(unfinished) = unfinished {
            let kdf = unfinished.kdf.clone();
            let stretched = self.stretch(password, kdf).await?;
            let (seed, code) = unfinished.open(&stretched).map_err(|_| {
                let message = "That isn't the password you chose when you \
                               began signing up on this device";
                TaskError::Other(ErrorView::new(ErrorKind::BadLogin, message))
            })?;
            return Ok(SignUpAttempt {
                keys: Keys::new(seed),
                code,
                stretched,
                unfinished,
                repeated: true,
            });
        }

        check_password(password.expose(), email).map_err(TaskError::Other)?;
        self.new_sign_up(password, invite).await
    }

    /// A new sign-up under `password`, which passed the checks: new keys
    /// and a new recovery code, both sealed under the password.
    async fn new_sign_up(
        &self,
        password: Secret,
        invite: Option<String>,
    ) -> Result<SignUpAttempt, TaskError> {
        let keys = Keys::from_rng(&mut SysRng::new());
        let code = RecoveryCode::from_rng(&mut SysRng::new());
        let kdf = KdfParams::from_rng(&mut SysRng::new());
        let stretched = self.stretch(password, kdf.clone()).await?;
        let rng = &mut SysRng::new();
        let unlock = stretched.unlock();
        let unfinished = UnfinishedSignUp {
            kdf,
            sealed_seed: unlock.seal_seed(rng, &keys.seed),
            sealed_code: unlock.seal_recovery_code(rng, &code),
            home: HomeId::from_rng(rng),
            invite,
        };
        Ok(SignUpAttempt {
            keys,
            code,
            stretched,
            unfinished,
            repeated: false,
        })
    }

    /// Keeps the account that `attempt` made, `number` with `email`, and
    /// shows its recovery code; then the account is ready.
    async fn signed_up(
        &self,
        epoch: u64,
        attempt: SignUpAttempt,
        number: AccountNumber,
        email: Option<String>,
    ) {
        // A new account's log is of epoch 0.
        let kept = self.keep_new(epoch, attempt, number, email, Some(0));
        if let Err(e) = kept.await {
            self.sign_up_failed(epoch, e).await;
        }
    }

    /// Keeps the account that `attempt` made or reset, `number` with
    /// `email`, and shows its recovery code, with the account ready. Its log
    /// is of `log_epoch`, if lexe.bot's answer said; else the first read
    /// tells, and the cloud home's record waits for it.
    async fn keep_new(
        &self,
        epoch: u64,
        attempt: SignUpAttempt,
        number: AccountNumber,
        email: Option<String>,
        log_epoch: Option<u32>,
    ) -> Result<(), TaskError> {
        let SignUpAttempt {
            keys,
            code,
            unfinished,
            ..
        } = attempt;
        let home = unfinished.home;
        // Kept first, so that whatever is lost after, this device can write
        // the home's record again.
        let made = MadeHome {
            account: number,
            home,
        };
        self.keep_json(Self::MADE_HOME, Some(&made)).await?;
        // A new password, as a sign-up's or a reset's, starts the count.
        let account = StoredAccount {
            number,
            email,
            kdf: unfinished.kdf,
            sealed_seed: unfinished.sealed_seed,
            sign_in_generation: 0,
        };
        self.keep(epoch, &account, &keys).await?;
        self.keep_sign_up(None).await?;
        let code = Secret::new(code.to_text().expose_secret().clone());
        let mut account = self.open(&account, keys, epoch)?;
        account.state.copies = self.kept_copies(&account.keys).await;

        // The account starts with its cloud home, which the outbox adds to
        // the log once it syncs.
        if let Some(log_epoch) = log_epoch {
            self.first_writer(&mut account, log_epoch).await?;
            let record = Self::cloud_home_record(&account.keys, home);
            let now = self.platform.now_ms();
            account
                .state
                .write(now, record, &account.keys)
                .expect("A home record seals");
        }
        let me = self.with_me(Some(Unlocked::of(&account)));
        if !self.set_session_in(epoch, Session::RecoveryCode { code, account })
        {
            return Ok(());
        }
        // The code may be saved at once, after which the account's effects
        // are dropped unless it is ready. So it is ready before any await.
        me.ready();
        if let Err(e) = me.register_cloud_home(home).await {
            me.error(e);
        }
        Ok(())
    }

    /// Shows why the sign-up that `epoch` names failed. One refused as
    /// malformed, for a bad invite or code, or for an address taken, made no
    /// account and never will, so the next sign-up is another. After any
    /// other answer, the account may yet be made from it, so its seed is
    /// kept.
    async fn sign_up_failed(&self, epoch: u64, e: TaskError) {
        if let TaskError::Stopped = e {
            return;
        }
        if Self::made_no_account(&e)
            && let Err(e) = self.keep_sign_up(None).await
        {
            self.error(e);
        }
        self.signed_out(epoch, e.view());
    }

    /// Whether lexe.bot refused a sign-up for good: it made no account.
    fn made_no_account(e: &TaskError) -> bool {
        let TaskError::Api(e) = e else {
            return false;
        };
        matches!(
            e.bot_kind(),
            Some(
                BotErrorKind::InviteRequired
                    | BotErrorKind::Rejection
                    | BotErrorKind::BadSignedRequest
                    | BotErrorKind::BadCode
                    | BotErrorKind::EmailTaken
            )
        )
    }

    /// Asks the server for the account of `attempt`'s keys, sending the
    /// sign-up, with `code` for its email, if it has none: gives its number.
    /// The device keeps the sign-up first, so that a lost answer loses
    /// nothing.
    async fn post_sign_up(
        &self,
        attempt: &SignUpAttempt,
        code: Option<MailedCode>,
    ) -> Result<AccountNumber, TaskError> {
        let SignUpAttempt {
            keys, unfinished, ..
        } = attempt;
        self.keep_sign_up(Some(unfinished)).await?;
        let grant = self.cloud_grant(keys).await?;
        let now = self.now_secs();
        let signup = SignupRequest {
            pk: *keys.account.public_key(),
            issued_at: now,
            agent_pk: *keys.agent.derive_agent_key_pair().public_key(),
            kdf: unfinished.kdf.clone(),
            auth_secret: attempt.stretched.auth(),
            sealed_seed: unfinished.sealed_seed.clone(),
            recovery: attempt.recovery(),
            email: code,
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
            Err(e) if e.bot_kind() == Some(BotErrorKind::AccountExists) => {
                let found = self.own_account(keys).await?;
                found.map(|found| found.account).ok_or(TaskError::Api(e))
            }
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

    /// lexe.cloud's grant, signed by the lexe.cloud user of `keys` for
    /// lexe.cloud's site, that lets lexe.bot's sponsor sign that user up: at
    /// sign-up, or to make the cloud home a computer again.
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
        Ok(CloudSignedRequest::sign_for(
            &user_key,
            &grant,
            &self.cloud_site,
        ))
    }

    /// The account `keys` sign for, if the server has one.
    async fn own_account(
        &self,
        keys: &Keys,
    ) -> Result<Option<BotAccount>, TaskError> {
        let token = match self.token_for(keys).await {
            Ok(token) => token,
            Err(TaskError::Api(e))
                if e.bot_kind() == Some(BotErrorKind::NotFound) =>
                return Ok(None),
            Err(e) => return Err(e),
        };
        let found = self.bot.get::<BotAccount>("/account", Some(&token));
        Ok(Some(found.await?))
    }

    /// The sign-up this device began and hasn't finished, if any.
    pub(super) async fn load_sign_up(
        &self,
    ) -> Result<Option<UnfinishedSignUp>, TaskError> {
        self.load_unfinished(Self::SIGN_UP).await
    }

    /// The sign-up or reset kept under `key`, if any. A record this client
    /// can't read, such as one kept before recovery codes could be replaced,
    /// counts as none, so the next attempt starts anew.
    async fn load_unfinished(
        &self,
        key: &str,
    ) -> Result<Option<UnfinishedSignUp>, TaskError> {
        let kept = self.platform.load(key.to_owned()).await?;
        Ok(kept.and_then(|json| serde_json::from_slice(&json).ok()))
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
        self.write(|p| p.store(Self::SIGN_UP.into(), json)).await?;
        self.update(|state| state.sign_up_unfinished = some);
        Ok(())
    }

    /// The `home` record of the account's cloud home `home`.
    pub(super) fn cloud_home_record(keys: &Keys, home: HomeId) -> Body {
        Body::Home(Home {
            home,
            home_kind: HomeKind::Cloud.into(),
            name: Self::CLOUD_HOME_NAME.to_owned(),
            pk: *keys.agent.derive_home_key(&home).public_key(),
            retired: false,
            rest: Map::new(),
        })
    }

    /// Tells the server of the cloud home that signing up created.
    async fn register_cloud_home(&self, home: HomeId) -> Result<(), TaskError> {
        let token = self.token().await?;
        let request = PutHomeRequest {
            kind: HomeKind::Cloud,
            name: Self::CLOUD_HOME_NAME.to_owned(),
            new: false,
            pk: None,
        };
        let path = format!("/homes/{home}");
        self.bot
            .put::<_, HomeStatus>(&path, &request, Some(&token))
            .await?;
        Ok(())
    }

    /// Signs in by the account's number, or by its email once the code
    /// mailed there is entered.
    async fn sign_in(&self, name: String, password: Secret) {
        let epoch = self.begin().await;
        if name.contains('@') {
            return self.sign_in_by_email(epoch, name, password).await;
        }
        let task = SessionTask::SignIn;
        let signed_in = async {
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
                auth_secret: stretched.auth(),
            };
            let sealed = self
                .bot
                .post::<_, LoginFinishResponse>("/login/finish", &request, None)
                .await?;
            let keys = Self::open_sealed(&stretched, &sealed)?;
            let account = StoredAccount {
                number,
                email: None,
                kdf: start.kdf,
                sealed_seed: sealed.sealed_seed,
                sign_in_generation: sealed.sign_in_generation,
            };
            self.keep(epoch, &account, &keys).await?;
            Ok::<_, TaskError>((account, keys))
        };
        match signed_in.await {
            Ok((account, keys)) =>
                self.unlocked(epoch, task, &account, keys).await,
            Err(e) => self.signed_out(epoch, e.sign_in_view(false)),
        }
    }

    /// Signs in by `email`: once lexe.bot takes the password, it mails a
    /// code there, which the session then awaits.
    async fn sign_in_by_email(
        &self,
        epoch: u64,
        email: String,
        password: Secret,
    ) {
        let task = SessionTask::SignIn;
        let mailed = async {
            let email = check_email(&email, ErrorKind::AccountNumber)
                .map_err(TaskError::Other)?;
            self.clear_leftover().await?;
            self.step(epoch, task, SessionStep::Contacting);
            let request = LoginStartRequest::Email(email.clone());
            let start = self
                .bot
                .post::<_, LoginStartResponse>("/login/start", &request, None)
                .await
                .map_err(|e| {
                    TaskError::in_field(e, ErrorKind::AccountNumber)
                })?;

            self.step(epoch, task, SessionStep::Stretching);
            let stretched = self.stretch(password, start.kdf.clone()).await?;

            // Proving the password to the server, which mails the code.
            self.step(epoch, task, SessionStep::Unlocking);
            let request = LoginCodeRequest {
                email: email.clone(),
                auth_secret: stretched.auth(),
                flow: None,
            };
            let mailed = self
                .bot
                .post::<_, FlowResponse>("/login/code", &request, None)
                .await?;
            Ok::<_, TaskError>(AwaitingCode {
                epoch,
                email,
                mailed,
                mailed_at: self.platform.now_ms(),
                invite_months: 0,
                attempt: CodeAttempt::SignIn {
                    kdf: start.kdf,
                    stretched,
                },
            })
        };
        match mailed.await {
            Ok(awaiting) => self.await_code(awaiting, None),
            Err(e) => self.signed_out(epoch, e.sign_in_view(true)),
        }
    }

    /// The keys that `sealed` holds, opened with the password that the
    /// server took: a seed that doesn't open is the server's fault.
    fn open_sealed(
        stretched: &Stretched,
        sealed: &LoginFinishResponse,
    ) -> Result<Keys, TaskError> {
        let seed = stretched.unlock().open_seed(&sealed.sealed_seed);
        let seed = seed.map_err(|_| {
            TaskError::other(
                "The copy of your account on lexe.bot's server can't be opened",
            )
        })?;
        Ok(Keys::new(seed))
    }

    // --- The mailed code --- //

    /// Awaits the code mailed for `awaiting`, showing `error`, unless its
    /// attempt was overtaken.
    fn await_code(&self, awaiting: AwaitingCode, error: Option<ErrorView>) {
        let epoch = awaiting.epoch;
        let session = Session::AwaitingCode {
            task: awaiting.attempt.task(),
            email: awaiting.email.clone(),
            mail_kept: awaiting.mailed.mail_kept,
            error,
            flow: Secret::new(awaiting.mailed.flow.clone()),
            invite: awaiting.attempt.invite(),
            invite_months: awaiting.invite_months,
            mailed_at: awaiting.mailed_at,
            password_needed: matches!(
                awaiting.attempt,
                CodeAttempt::Resumed { .. }
            ),
        };
        {
            let mut shared = self.lock();
            if shared.epoch != epoch {
                return;
            }
            shared.awaiting = Some(awaiting);
        }
        self.set_session_in(epoch, session);
    }

    /// What the session awaits a code for, unless its attempt was
    /// overtaken.
    fn take_awaiting(&self) -> Option<AwaitingCode> {
        let mut shared = self.lock();
        let awaiting = shared.awaiting.take()?;
        (awaiting.epoch == shared.epoch).then_some(awaiting)
    }

    /// Ends the sign-up or the sign-in that awaits `code`, once a step taken
    /// up again has its password. A wrong code, or one whose flow ended,
    /// awaits another; a wrong password, where the step asked for it, is
    /// asked for again.
    async fn enter_code(&self, code: Secret, password: Option<Secret>) {
        let Some(awaiting) = self.take_awaiting() else {
            return;
        };
        let resumed = matches!(awaiting.attempt, CodeAttempt::Resumed { .. });
        let Some(awaiting) = self.with_password(awaiting, password).await
        else {
            return;
        };
        let AwaitingCode {
            epoch,
            email,
            mailed,
            mailed_at,
            invite_months,
            attempt,
        } = awaiting;
        let entered = MailedCode {
            flow: mailed.flow.clone(),
            code: code.expose().trim().to_owned(),
        };
        let refused = |e: &TaskError, kind| e.bot_kind() == Some(kind);

        match attempt {
            CodeAttempt::SignUp(attempt) => {
                let task = SessionTask::SignUp;
                self.step(epoch, task, SessionStep::Contacting);
                match self.post_sign_up(&attempt, Some(entered)).await {
                    Ok(number) =>
                        self.signed_up(epoch, *attempt, number, Some(email))
                            .await,
                    Err(e) if refused(&e, BotErrorKind::BadCode) => {
                        // No account was made, so none may yet be.
                        if let Err(e) = self.keep_sign_up(None).await {
                            self.error(e);
                        }
                        let attempt = CodeAttempt::SignUp(attempt);
                        let awaiting = AwaitingCode {
                            epoch,
                            email,
                            mailed,
                            mailed_at,
                            invite_months,
                            attempt,
                        };
                        self.await_code(awaiting, Some(e.view()));
                    }
                    Err(e) => self.sign_up_failed(epoch, e).await,
                }
            }
            CodeAttempt::SignIn { kdf, stretched } => {
                let task = SessionTask::SignIn;
                self.step(epoch, task, SessionStep::Unlocking);
                let request = LoginFinishRequest::Email {
                    email: email.clone(),
                    auth_secret: stretched.auth(),
                    code: entered,
                };
                let finished = self
                    .finish_sign_in_by_email(epoch, &request, &kdf, &stretched)
                    .await;
                let retry = |attempt, e: TaskError| {
                    let awaiting = AwaitingCode {
                        epoch,
                        email,
                        mailed,
                        mailed_at,
                        invite_months,
                        attempt,
                    };
                    self.await_code(awaiting, Some(e.sign_in_view(true)));
                };
                match finished {
                    Ok((account, keys)) =>
                        self.unlocked(epoch, task, &account, keys).await,
                    Err(e) if refused(&e, BotErrorKind::BadCode) =>
                        retry(CodeAttempt::SignIn { kdf, stretched }, e),
                    Err(e)
                        if resumed && refused(&e, BotErrorKind::BadLogin) =>
                        retry(CodeAttempt::sign_in_without_password(), e),
                    Err(e) => self.signed_out(epoch, e.sign_in_view(true)),
                }
            }
            CodeAttempt::Resumed { .. } => unreachable!("Given its password"),
        }
    }

    /// Signs in by email with `request`, which holds the mailed code: keeps
    /// the account, whose number and email lexe.bot then tells.
    async fn finish_sign_in_by_email(
        &self,
        epoch: u64,
        request: &LoginFinishRequest,
        kdf: &KdfParams,
        stretched: &Stretched,
    ) -> Result<(StoredAccount, Keys), TaskError> {
        let sealed = self
            .bot
            .post::<_, LoginFinishResponse>("/login/finish", request, None)
            .await?;
        let keys = Self::open_sealed(stretched, &sealed)?;
        let token = self.token_for(&keys).await?;
        let found = self.bot.get::<BotAccount>("/account", Some(&token));
        let found = found.await?;
        let account = StoredAccount {
            number: found.account,
            email: found.email,
            kdf: kdf.clone(),
            sealed_seed: sealed.sealed_seed,
            sign_in_generation: sealed.sign_in_generation,
        };
        self.keep(epoch, &account, &keys).await?;
        Ok((account, keys))
    }

    /// Mails another code in the same flow, so that one mailed before still
    /// works, or in a new flow, if the last has ended. A sign-in taken up
    /// again takes its password first, as lexe.bot mails it a code only for
    /// that.
    async fn resend_code(&self, password: Option<Secret>) {
        let Some(awaiting) = self.take_awaiting() else {
            return;
        };
        let resumed = matches!(
            awaiting.attempt,
            CodeAttempt::Resumed {
                task: CodeTask::SignIn,
                ..
            }
        );
        let awaiting = match resumed {
            true => self.with_password(awaiting, password).await,
            false => Some(awaiting),
        };
        let Some(mut awaiting) = awaiting else {
            return;
        };
        let email = awaiting.email.clone();
        let flow = Some(awaiting.mailed.flow.clone());
        let mailed = match &awaiting.attempt {
            CodeAttempt::SignIn { stretched, .. } => {
                let request = LoginCodeRequest {
                    email,
                    auth_secret: stretched.auth(),
                    flow,
                };
                self.bot
                    .post::<_, FlowResponse>("/login/code", &request, None)
                    .await
                    .map(|mailed| (mailed, 0))
            }
            CodeAttempt::SignUp(_) | CodeAttempt::Resumed { .. } => {
                let request = SignupCodeRequest {
                    email,
                    invite: awaiting.attempt.invite(),
                    flow,
                };
                self.bot
                    .post::<_, SignupCodeResponse>(
                        "/signup/code",
                        &request,
                        None,
                    )
                    .await
                    .map(|answer| (answer.mailed, answer.invite_months))
            }
        };
        let error = match mailed {
            Ok((mailed, invite_months)) => {
                awaiting.mailed = mailed;
                awaiting.mailed_at = self.platform.now_ms();
                awaiting.invite_months = invite_months;
                None
            }
            Err(e) => {
                // A sign-up refused for good, as for an invite revoked
                // since, ends.
                let e = TaskError::from(e);
                let task = awaiting.attempt.task();
                if task == CodeTask::SignUp && Self::made_no_account(&e) {
                    return self.sign_up_failed(awaiting.epoch, e).await;
                }
                if resumed && e.bot_kind() == Some(BotErrorKind::BadLogin) {
                    awaiting.attempt = CodeAttempt::sign_in_without_password();
                }
                Some(Self::code_error(task, &e))
            }
        };
        self.await_code(awaiting, error);
    }

    /// Takes the session back to a code step that this device lost: the
    /// password is asked again. Only while signed out.
    async fn resume_code(
        &self,
        email: String,
        mailed: FlowResponse,
        mailed_at: u64,
        invite_months: u32,
        attempt: CodeAttempt,
    ) {
        let signed_out = self
            .update(|state| matches!(state.session, Session::SignedOut { .. }));
        if signed_out != Some(true) {
            return;
        }
        let epoch = self.begin().await;
        let awaiting = AwaitingCode {
            epoch,
            email,
            mailed,
            mailed_at,
            invite_months,
            attempt,
        };
        self.await_code(awaiting, None);
    }

    /// `awaiting`, with the password that a step taken up again asks for:
    /// a sign-up under it, or a sign-in with it stretched. Otherwise the
    /// step shows why, and asks for it again.
    async fn with_password(
        &self,
        mut awaiting: AwaitingCode,
        password: Option<Secret>,
    ) -> Option<AwaitingCode> {
        let CodeAttempt::Resumed { task, invite } = &awaiting.attempt else {
            return Some(awaiting);
        };
        let task = *task;
        let epoch = awaiting.epoch;
        let attempt = async {
            let password = password.ok_or_else(|| {
                let message = "Enter your password";
                TaskError::Other(ErrorView::new(ErrorKind::Password, message))
            })?;
            self.clear_leftover().await?;
            match task {
                CodeTask::SignUp => {
                    let email = Some(awaiting.email.as_str());
                    let attempt = self
                        .prepare_sign_up(epoch, password, email, invite.clone())
                        .await?;
                    Ok(CodeAttempt::SignUp(Box::new(attempt)))
                }
                CodeTask::SignIn => {
                    let step = SessionTask::SignIn;
                    self.step(epoch, step, SessionStep::Contacting);
                    let request =
                        LoginStartRequest::Email(awaiting.email.clone());
                    let start = self
                        .bot
                        .post::<_, LoginStartResponse>(
                            "/login/start",
                            &request,
                            None,
                        )
                        .await?;
                    self.step(epoch, step, SessionStep::Stretching);
                    let stretched =
                        self.stretch(password, start.kdf.clone()).await?;
                    Ok::<_, TaskError>(CodeAttempt::SignIn {
                        kdf: start.kdf,
                        stretched,
                    })
                }
            }
        };
        match attempt.await {
            Ok(attempt) => {
                awaiting.attempt = attempt;
                Some(awaiting)
            }
            Err(TaskError::Stopped) => None,
            Err(e) => {
                self.await_code(awaiting, Some(Self::code_error(task, &e)));
                None
            }
        }
    }

    /// What to tell the user of a refusal at a `task`'s code step.
    fn code_error(task: CodeTask, e: &TaskError) -> ErrorView {
        match task {
            CodeTask::SignUp => e.view(),
            CodeTask::SignIn => e.sign_in_view(true),
        }
    }

    /// Gives up on the code: what the password stretched into is dropped.
    fn cancel_code(&self) {
        if let Some(awaiting) = self.take_awaiting() {
            let session = Session::SignedOut { error: None };
            self.set_session_in(awaiting.epoch, session);
        }
    }

    async fn recover(&self, code: Secret, password: Secret) {
        let epoch = self.begin().await;
        let task = SessionTask::Recover;
        let recovered = async {
            self.clear_leftover().await?;
            let code = RecoveryCode::from_text(code.expose()).map_err(|e| {
                TaskError::Other(ErrorView::new(
                    ErrorKind::RecoveryCode,
                    e.to_string(),
                ))
            })?;
            check_password(password.expose(), None)
                .map_err(TaskError::Other)?;

            // The seed's account key proves the account, whose number the
            // server then tells.
            self.step(epoch, task, SessionStep::Contacting);
            let keys = Keys::new(self.recovered_seed(&code).await?);
            let token = self.token_for(&keys).await?;
            let found =
                self.bot.get::<BotAccount>("/account", Some(&token)).await?;
            let number = found.account;

            self.step(epoch, task, SessionStep::Stretching);
            let kdf = KdfParams::from_rng(&mut SysRng::new());
            let stretched = self.stretch(password, kdf.clone()).await?;
            let sealed_seed =
                stretched.unlock().seal_seed(&mut SysRng::new(), &keys.seed);

            let request = SetPasswordRequest {
                kdf: kdf.clone(),
                auth_secret: stretched.auth(),
                sealed_seed: sealed_seed.clone(),
                proof: PasswordProof::RecoveryId(code.derive_recovery_id()),
            };
            let changed = self.bot.put::<_, PasswordResponse>(
                "/account/password",
                &request,
                Some(&token),
            );
            let changed = changed.await?;
            let account = StoredAccount {
                number,
                email: found.email,
                kdf,
                sealed_seed,
                sign_in_generation: changed.sign_in_generation,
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

    /// The seed that the server keeps sealed under `code`'s key, which it
    /// finds by the code's id.
    async fn recovered_seed(
        &self,
        code: &RecoveryCode,
    ) -> Result<BotSeed, TaskError> {
        let request = RecoverStartRequest {
            recovery_id: code.derive_recovery_id(),
        };
        let found = self
            .bot
            .post::<_, RecoverStartResponse>("/recover/start", &request, None)
            .await
            .map_err(|e| match e.bot_kind() {
                Some(BotErrorKind::NotFound) =>
                    TaskError::Other(ErrorView::new(
                        ErrorKind::RecoveryCode,
                        "No account has this recovery code",
                    )),
                _ => TaskError::Api(e),
            })?;
        // lexe.bot found its copy by the code, so it is at fault if the code
        // doesn't open it.
        let seed = code.derive_recovery_key().open_seed(&found.sealed_seed);
        seed.map_err(|_| {
            TaskError::other(
                "lexe.bot's copy of your account's keys is damaged",
            )
        })
    }

    // --- Reset by email --- //

    /// Asks lexe.bot to mail `email` the links that reset its account, if
    /// an account has this address.
    pub(super) async fn ask_reset(
        &self,
        email: String,
    ) -> Result<(), ErrorView> {
        let email = check_email(&email, ErrorKind::Email)?;
        let request = ResetStartRequest { email };
        let asked = self.bot.post::<_, Empty>("/reset/start", &request, None);
        match asked.await {
            Ok(Empty {}) => Ok(()),
            Err(e) => Err(TaskError::in_field(e, ErrorKind::Email).view()),
        }
    }

    /// What the mailed link `token` does.
    pub(super) async fn look_at_link(
        &self,
        token: &Secret,
    ) -> Result<LinkView, ErrorView> {
        let request = LinkRequest {
            token: token.expose().to_owned(),
        };
        let link =
            self.bot
                .post::<_, LinkResponse>("/reset/look", &request, None);
        link.await.map(LinkView::of).map_err(|e| e.view())
    }

    /// Stops the plan's renewal by the mailed link `token`.
    pub(super) async fn stop_renewal(
        &self,
        token: &Secret,
    ) -> Result<RenewalView, ErrorView> {
        let request = LinkRequest {
            token: token.expose().to_owned(),
        };
        let renewal =
            self.bot
                .post::<_, Renewal>("/reset/renewal", &request, None);
        renewal.await.map(RenewalView::of).map_err(|e| e.view())
    }

    // --- The waiting list --- //

    /// Whether signing up needs an invite, as lexe.bot says.
    pub(super) async fn signup_policy(
        &self,
    ) -> Result<SignupPolicy, ErrorView> {
        let policy = self.bot.get("/signup/policy", None);
        policy.await.map(SignupPolicy::of).map_err(|e| e.view())
    }

    /// Asks lexe.bot to mail `email` a link that confirms its place on the
    /// waiting list.
    pub(super) async fn join_waitlist(
        &self,
        email: String,
    ) -> Result<(), ErrorView> {
        let email = check_email(&email, ErrorKind::Email)?;
        let request = WaitlistJoinRequest { email };
        let joined =
            self.bot.post::<_, Empty>("/waitlist/join", &request, None);
        match joined.await {
            Ok(Empty {}) => Ok(()),
            Err(e) => Err(TaskError::in_field(e, ErrorKind::Email).view()),
        }
    }

    /// Follows the waiting list's mailed link `token` to `path`: confirms
    /// its address's place, or takes it off.
    pub(super) async fn follow_waitlist_link(
        &self,
        path: &str,
        token: &Secret,
    ) -> Result<(), ErrorView> {
        let request = LinkRequest {
            token: token.expose().to_owned(),
        };
        let followed = self.bot.post::<_, Empty>(path, &request, None);
        followed.await.map(|Empty {}| ()).map_err(|e| e.view())
    }

    /// Resets the account of the mailed link `token` under `password`, as a
    /// sign-up makes an account; then keeps it in place of all that the
    /// device kept. As a sign-up's, the reset is kept before it is sent, so
    /// that a lost answer loses nothing: under the same password, it is
    /// sent again, and found done.
    pub(super) async fn reset_account(
        &self,
        token: Secret,
        password: Secret,
    ) -> Result<(), TaskError> {
        let (held, started) = {
            let shared = self.lock();
            (shared.lease.is_some(), shared.device.is_some())
        };
        if !held {
            return Err(TaskError::other(
                "lexe.bot is open in another tab or window",
            ));
        }
        if !started {
            return Err(TaskError::other(
                "This device's saved data can't be read",
            ));
        }
        let attempt = self.prepare_reset(password).await?;
        let (number, email, log_epoch) =
            match self.post_reset(&token, &attempt).await {
                Ok(reset) => (reset.account, None, Some(reset.epoch)),
                // It went through before, its answer lost, if the new account
                // key has the account.
                Err(TaskError::Api(e))
                    if e.bot_kind() == Some(BotErrorKind::AccountExists) =>
                {
                    let found = self.own_account(&attempt.keys).await?;
                    let found = found.ok_or(TaskError::Api(e))?;
                    (found.account, found.email, None)
                }
                Err(e) => {
                    if Self::made_no_reset(&e) {
                        self.keep_json::<UnfinishedSignUp>(Self::RESET, None)
                            .await?;
                    }
                    return Err(e);
                }
            };

        // Cleared as by a sign-out, which forgets the kept reset too. If
        // that fails, what the device keeps shows again.
        let kept = async {
            self.forget_account().await?;
            let epoch = self.lock().epoch;
            self.keep_new(epoch, attempt, number, email, log_epoch)
                .await
        };
        let kept = kept.await;
        if kept.is_err() {
            self.start().await;
        }
        kept
    }

    /// The reset to send: the one this device began, if `password` opens
    /// it, or a new one.
    async fn prepare_reset(
        &self,
        password: Secret,
    ) -> Result<SignUpAttempt, TaskError> {
        check_password(password.expose(), None).map_err(TaskError::Other)?;
        if let Some(kept) = self.load_unfinished(Self::RESET).await? {
            let stretched =
                self.stretch(password.clone(), kept.kdf.clone()).await?;
            if let Ok((seed, code)) = kept.open(&stretched) {
                return Ok(SignUpAttempt {
                    keys: Keys::new(seed),
                    code,
                    stretched,
                    unfinished: kept,
                    repeated: true,
                });
            }
        }
        self.new_sign_up(password, None).await
    }

    /// Sends the reset `attempt` for the link `token`, after keeping it.
    async fn post_reset(
        &self,
        token: &Secret,
        attempt: &SignUpAttempt,
    ) -> Result<ResetResponse, TaskError> {
        let SignUpAttempt {
            keys, unfinished, ..
        } = attempt;
        self.keep_json(Self::RESET, Some(unfinished)).await?;
        let grant = self.cloud_grant(keys).await?;
        let reset = ResetRequest {
            token: token.expose().to_owned(),
            pk: *keys.account.public_key(),
            issued_at: self.now_secs(),
            agent_pk: *keys.agent.derive_agent_key_pair().public_key(),
            kdf: unfinished.kdf.clone(),
            auth_secret: attempt.stretched.auth(),
            sealed_seed: unfinished.sealed_seed.clone(),
            recovery: attempt.recovery(),
            cloud: Some(CloudSignup {
                home: unfinished.home,
                grant,
            }),
        };
        let signed =
            SignedRequest::sign(&keys.account, &SignedPayload::Reset(reset));
        let posted = self.while_signup_pending(|| {
            self.bot.post::<_, ResetResponse>("/reset", &signed, None)
        });
        Ok(posted.await?)
    }

    /// Whether lexe.bot refused a reset before taking its link, so that its
    /// keys made no account: lexe.bot checks the keys before the link.
    fn made_no_reset(e: &TaskError) -> bool {
        let TaskError::Api(e) = e else {
            return false;
        };
        matches!(
            e.bot_kind(),
            Some(
                BotErrorKind::LinkGone
                    | BotErrorKind::Rejection
                    | BotErrorKind::BadSignedRequest
            )
        )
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
                .unlock()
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

    /// Locks the account: its seed is gone before it shows as locked. Then
    /// lexe.bot is asked to end the device's token, apart, so that neither
    /// the lock nor an unlock after it waits on the network. An unlocked
    /// account whose seed can't be deleted, which a restart would open,
    /// opens again, saying why, so that Lock can be asked again.
    async fn lock_account(&self) {
        let (keys, token) = {
            let shared = self.lock();
            let keys = shared.unlocked.as_ref().map(|me| me.keys.clone());
            (keys, shared.token.as_ref().map(|t| t.token.clone()))
        };
        let Some(account) = self.end_session().await else {
            // A code awaited, which ending the session dropped, is given up.
            self.update(|state| {
                if let Session::AwaitingCode { .. } = state.session {
                    state.session = Session::SignedOut { error: None };
                }
            });
            return;
        };
        if let Err(e) = self.forget_seed().await {
            return self.stay(&account, keys, e).await;
        }
        self.set_session(Session::Locked {
            number: account.number,
            error: None,
        });
        if let Some(token) = token {
            self.spawn_end_token(token);
        }
    }

    /// Shows `account` as it was before a lock or a sign-out that failed
    /// with `error`, saying why: open again with `keys`, as it was unlocked,
    /// unless the session was overtaken; else locked.
    async fn stay(
        &self,
        account: &StoredAccount,
        keys: Option<Arc<Keys>>,
        error: TaskError,
    ) {
        match keys {
            Some(keys) if !matches!(error, TaskError::Stopped) => {
                let keys = Keys::from_seed_bytes(*keys.seed_bytes());
                let epoch = self.lock().epoch;
                self.unlock_with(account, keys, epoch).await;
                self.error(error);
            }
            _ => self.set_session(Session::Locked {
                number: account.number,
                error: Some(error.view()),
            }),
        }
    }

    /// Keeps this device's choice to keep the account unlocked across
    /// restarts, with the seed to match at once: switched off, the seed goes
    /// before the choice is kept, so that a failure leaves the choice as it
    /// was, and the session goes on with the seed in memory; switched on
    /// while unlocked, the seed is kept after the choice.
    async fn keep_unlocked(&self, keep: bool) {
        let kept = async {
            if !keep {
                self.forget_seed().await?;
            }
            self.keep_json(Self::KEEP_UNLOCKED, Some(&keep)).await?;
            self.update(|state| state.keep_unlocked = Some(keep));
            let unlocked = self.lock().unlocked.clone();
            match unlocked {
                Some(me) if keep => self.keep_seed(me.epoch, &me.keys).await,
                _ => Ok(()),
            }
        };
        if let Err(e) = kept.await {
            self.error(e);
        }
    }

    /// Keeps the user's consent to send what they write to the AI models,
    /// until a sign-out clears it. A failure leaves it unset, saying why.
    async fn consent_to_models(&self) {
        // A sign-out that ran first has cleared the device, so keeping it now
        // would pass it to the next account to sign in here.
        if self.lock().unlocked.is_none() {
            return;
        }
        if let Err(e) = self.keep_json(Self::MODEL_CONSENT, Some(&true)).await {
            return self.error(e);
        }
        self.update(|state| state.model_consent = true);
    }

    /// Signs out once the device forgets the account, and its own identity,
    /// which was the account's: meanwhile the session is working on it, so
    /// no message is sent. A clear that fails keeps the account on the
    /// device, so it stays as it was, saying why, and Sign out can be asked
    /// again.
    ///
    /// Before the clear, lexe.bot is asked to end the device's token, by
    /// [`Self::end_token`]. A device that stays signed in mints another, as
    /// after any expiry.
    async fn sign_out(&self) {
        let (account, keys, token) = {
            let shared = self.lock();
            let keys = shared.unlocked.as_ref().map(|me| me.keys.clone());
            let token = shared.token.as_ref().map(|t| t.token.clone());
            (shared.account.clone(), keys, token)
        };
        self.set_session(Session::Working {
            task: SessionTask::SignOut,
            step: SessionStep::Clearing,
        });

        // The session's tasks end first, so that none uses the token once
        // it ends, or mints another.
        self.end_session().await;
        if let Some(token) = token {
            self.end_token(&token).await;
        }

        let Err(e) = self.forget_account().await else {
            return self.set_session(Session::SignedOut { error: None });
        };
        // A clear that went through, then failed to renew the device's
        // identity, kept nothing of the account.
        let kept = self.load_json::<StoredAccount>(Self::ACCOUNT).await;
        match account.filter(|_| !matches!(kept, Ok(None))) {
            Some(account) => {
                self.lock().account = Some(account.clone());
                self.stay(&account, keys, e).await;
            }
            None => {
                let error = Some(e.view());
                self.set_session(Session::SignedOut { error });
            }
        }
    }

    /// Asks lexe.bot to end `token`, and no other, waiting
    /// [`Self::END_TOKEN_WAIT`] at most. The answer changes nothing. A token
    /// not ended, as when the page or app closes first, runs out by itself
    /// within minutes.
    async fn end_token(&self, token: &str) {
        let ended = pin!(self.bot.delete::<Empty>("/auth", Some(token)));
        let waited = self.platform.sleep(Self::END_TOKEN_WAIT);
        future::select(ended, waited).await;
    }

    /// [`Self::end_token`], in a task of its own, which nothing waits on and
    /// the session's end doesn't stop.
    pub(super) fn spawn_end_token(&self, token: String) {
        let ctx = self.clone();
        self.spawn_guarded(Box::pin(async move {
            ctx.end_token(&token).await;
        }));
    }

    /// Forgets everything this device keeps, which it can't read, and
    /// signs out; if that fails, it stays failed, saying why.
    async fn reset_device(&self) {
        let session = match self.forget_account().await {
            Ok(()) => {
                self.lock().unreadable = false;
                Session::SignedOut { error: None }
            }
            Err(e) => Session::Failed {
                error: e.view(),
                unreadable: true,
            },
        };
        self.update(|state| state.sign_up_unfinished = false);
        self.set_session(session);
    }

    /// Forgets the account of the session that `epoch` names, deleted or
    /// reset, as signing out does, then signs out with `notice`. Does nothing
    /// if that session ended: the account was forgotten already, or a lock
    /// or a sign-out ended it, and the next session learns of it itself.
    ///
    /// Where two clients can hold the lease at once, the other may have kept
    /// a newer account over this session's, such as the account reset anew.
    /// So the device is cleared only while it keeps this session's account,
    /// as read just before the clear; else the session ends alone, and the
    /// client shows what the device keeps.
    pub(super) async fn forget_gone(&self, epoch: u64, notice: ErrorView) {
        if self.lock().epoch != epoch {
            return;
        }
        let opened = self.end_session().await;
        let kept = self.load_json::<StoredAccount>(Self::ACCOUNT).await;
        let keeps_it = match (opened, kept) {
            (Some(opened), Ok(Some(kept))) =>
                kept.sealed_seed == opened.sealed_seed,
            _ => false,
        };
        if !keeps_it {
            return self.start().await;
        }
        if let Err(e) = self.forget_account().await {
            tracing::warn!("Couldn't clear the gone account: {e}");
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
                .unlock()
                .open_seed(&account.sealed_seed)
                .map_err(|_| wrong())?;

            let kdf = KdfParams::from_rng(&mut SysRng::new());
            let new = self.stretch(password, kdf.clone()).await?;
            let sealed_seed = new.unlock().seal_seed(&mut SysRng::new(), &seed);
            let request = SetPasswordRequest {
                kdf: kdf.clone(),
                auth_secret: new.auth(),
                sealed_seed: sealed_seed.clone(),
                proof: PasswordProof::AuthSecret(old.auth()),
            };
            let token = ctx.token().await?;
            // The change ends the account key's other tokens, and closes
            // this device's sockets too. So no token is minted until the
            // device has the generation the change counted, which the
            // mint's answer then says.
            let minting = ctx.hold_mints().await;
            let changed = ctx.bot.put::<_, PasswordResponse>(
                "/account/password",
                &request,
                Some(&token),
            );
            let sign_in_generation = match changed.await {
                Ok(changed) => changed.sign_in_generation,
                // An answer lost may hide a change that went through, which
                // the device then keeps as if the answer had come.
                Err(e) if e.unanswered() =>
                    ctx.confirmed_change(&account, &kdf).await.ok_or(e)?,
                Err(e) => return Err(e.into()),
            };
            // The account as the server now has it, and the seed unless the
            // device locked meanwhile.
            let account = StoredAccount {
                kdf,
                sealed_seed,
                sign_in_generation,
                ..account
            };
            // The next mint compares with the new generation, unless the
            // device locked or signed out meanwhile.
            {
                let mut shared = self.lock();
                if shared.epoch == epoch {
                    shared.account = Some(account.clone());
                }
            }
            drop(minting);
            Ok::<_, TaskError>((account, seed))
        };
        let changed = changed.await;
        let error = changed.as_ref().err().map(|e| e.view());
        self.update(|state| state.password_changed(error));
        let Ok((account, seed)) = changed else {
            return;
        };

        // The change went through, so a failure to keep it is the device's
        // alone, shown apart. The record left from before signs the device
        // out at its next start, saying the password changed.
        let kept = async {
            self.keep_account(&account).await?;
            self.keep_seed(epoch, &Keys::new(seed)).await
        };
        if let Err(e) = kept.await {
            self.error(e);
        }
    }

    /// The sign-in generation that this device's change of `account`'s
    /// password counted, if one whose answer was lost went through: a mint
    /// says a generation above the one `account` keeps, and lexe.bot's
    /// parameters for the password, which each change draws anew, are then
    /// still `kdf`, those the change sent, so no other change came since.
    /// `None` if either read fails or says otherwise. The generation must be
    /// above, as a change still in flight may land after the mint, which
    /// then says the one from before it; and the mint comes first, as a
    /// change by another device between the two reads would otherwise go
    /// unseen. The mint's token is wanted for its generation alone, so it is
    /// ended, apart.
    async fn confirmed_change(
        &self,
        account: &StoredAccount,
        kdf: &KdfParams,
    ) -> Option<u64> {
        let now = self.now_secs();
        let signed = self
            .with_keys(|keys| auth_request(&keys.account, now))
            .ok()?;
        let minted = self.bot.post::<_, AuthResponse>("/auth", &signed, None);
        let minted = minted.await.ok()?;
        self.spawn_end_token(minted.token);
        if minted.sign_in_generation <= account.sign_in_generation {
            return None;
        }
        let request = LoginStartRequest::Account(account.number);
        let start = self.bot.post::<_, LoginStartResponse>(
            "/login/start",
            &request,
            None,
        );
        let confirmed = start.await.ok()?.kdf == *kdf;
        if confirmed {
            tracing::info!(
                "A password change whose answer was lost went through"
            );
        }
        confirmed.then_some(minted.sign_in_generation)
    }

    // --- The recovery code --- //

    /// Makes a new recovery code, once `password` opens the account's seed
    /// here, and shows it. The code is held in memory only, as is the
    /// request that `send_recovery_code` sends.
    async fn replace_recovery_code(&self, password: Secret) {
        let (Some(account), Some(me)) = ({
            let shared = self.lock();
            (shared.account.clone(), shared.unlocked.clone())
        }) else {
            return;
        };
        let ctx = self.with_me(Some(me));
        let made = async {
            let stretched = self.stretch(password, account.kdf.clone()).await?;
            let seed = stretched.unlock().open_seed(&account.sealed_seed);
            let seed = seed.map_err(|_| {
                TaskError::Other(ErrorView::new(
                    ErrorKind::BadLogin,
                    "Wrong password",
                ))
            })?;

            let code = RecoveryCode::from_rng(&mut SysRng::new());
            let rng = &mut SysRng::new();
            ctx.hold_new_recovery(NewRecovery {
                request: SetRecoveryRequest {
                    auth_secret: stretched.auth(),
                    recovery: RecoveryPair::new(rng, &code, &seed),
                },
                maybe_taken: false,
            })?;
            Ok::<_, TaskError>(Secret::new(
                code.to_text().expose_secret().clone(),
            ))
        };
        let change = match made.await {
            Ok(code) => RecoveryChange::Showing {
                code,
                error: None,
                maybe_taken: false,
            },
            Err(TaskError::Stopped) => return,
            Err(e) => RecoveryChange::Refused { error: e.view() },
        };
        ctx.update_account(|account| account.recovery_change = Some(change));
    }

    /// Sends the new recovery code, which replaces the old once lexe.bot
    /// takes it. A failure leaves it shown, to send again: after a refusal
    /// the old code still works, but after no answer, or a server error,
    /// lexe.bot may have taken the new one.
    async fn send_recovery_code(&self) {
        let Some(me) = self.lock().unlocked.clone() else {
            return;
        };
        let ctx = self.with_me(Some(me));
        let Some(mut new) = ctx.lock().new_recovery.take() else {
            return;
        };
        let sent = async {
            let token = ctx.token().await?;
            let path = "/account/recovery";
            let put = ctx
                .bot
                .put::<_, Empty>(path, &new.request, Some(&token))
                .await;
            new.maybe_taken |= put.as_ref().is_err_and(ApiError::unanswered);
            put?;
            Ok::<_, TaskError>(())
        };
        let error = match sent.await {
            Ok(()) => None,
            Err(TaskError::Stopped) => return,
            Err(e) => {
                let maybe_taken = new.maybe_taken;
                if ctx.hold_new_recovery(new).is_err() {
                    return;
                }
                let why = e.password_view();
                let error = ErrorView::recovery_code_unsent(why, maybe_taken);
                Some((error, maybe_taken))
            }
        };
        ctx.update_account(|account| {
            let Some(RecoveryChange::Sending { code }) =
                account.recovery_change.take()
            else {
                return;
            };
            account.recovery_change =
                error.map(|(error, maybe_taken)| RecoveryChange::Showing {
                    code,
                    error: Some(error),
                    maybe_taken,
                });
            account.no_recovery_code &= account.recovery_change.is_some();
        });
    }

    /// Holds `new`, a new recovery code's request, unless the session it
    /// was made for ended.
    fn hold_new_recovery(&self, new: NewRecovery) -> Result<(), TaskError> {
        let me = self.me.as_ref().ok_or(TaskError::Stopped)?;
        let mut shared = self.lock();
        if shared.epoch != me.epoch {
            return Err(TaskError::Stopped);
        }
        shared.new_recovery = Some(new);
        Ok(())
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
        let mut unrevoked = Vec::new();
        let deleted = async {
            let stretched = ctx.stretch_with_latest_kdf(password).await?;

            // A lock or a sign-out since stops it before it asks.
            ctx.check_current()?;
            let number = ctx.read_account(|account| account.number)?;
            unrevoked = ctx.disconnect_all(number, &stretched).await?;
            ctx.check_current()?;
            let deleting = Some(AccountDeletion::Deleting);
            ctx.update_account(|account| account.deletion = deleting);
            ctx.withdraw_deposit().await?;
            let token = ctx.token().await?;
            let request = DeleteAccountRequest {
                auth_secret: stretched.auth(),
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
                let notice = ErrorView::account_deleted_here(&unrevoked);
                self.forget_gone(epoch, notice).await
            }
            Some(error) => {
                let refused = Some(AccountDeletion::Refused { error });
                ctx.update_account(|account| account.deletion = refused);
            }
        }
    }

    /// Has each home disconnect its connections to the user's mail and
    /// calendar before the account is deleted, once lexe.bot takes the
    /// password, which a wrong one would otherwise disconnect for nothing.
    /// A cloud home asleep wakes for it. Waits up to
    /// [`Self::DISCONNECT_WAIT`] for the answers, and returns those not
    /// revoked, whose home didn't answer or couldn't revoke, for the
    /// notice to name.
    async fn disconnect_all(
        &self,
        number: AccountNumber,
        stretched: &Stretched,
    ) -> Result<Vec<(String, Option<String>)>, TaskError> {
        let live = self.read_account(|a| a.state.live_connections())?;
        if live.is_empty() {
            return Ok(Vec::new());
        }
        let request = LoginFinishRequest::Account {
            account: number,
            auth_secret: stretched.auth(),
        };
        self.bot
            .post::<_, LoginFinishResponse>("/login/finish", &request, None)
            .await?;
        self.check_current()?;

        let now = self.platform.now_ms();
        self.update_account(|account| {
            account.deletion = Some(AccountDeletion::Disconnecting);
            let state = &mut account.state;
            for &(home, connection) in &live {
                if state.disconnect_asked(connection) {
                    continue;
                }
                let body = Body::Request {
                    home,
                    chat: None,
                    request: Request::Disconnect { connection },
                    run: None,
                    trial: None,
                };
                // One that can't be written goes unanswered, and is named.
                let _ = state.write(now, body, &account.keys);
            }
        });
        self.outbox_changed();
        let homes = live.iter().map(|(home, _)| *home).collect::<BTreeSet<_>>();
        for home in homes {
            let ctx = self.clone();
            self.spawn_task(Box::pin(async move {
                ctx.wake_unless_starting(home, false).await
            }));
        }

        let ids = live.iter().map(|(_, id)| *id).collect::<Vec<_>>();
        let answered = |account: &Account| {
            ids.iter().all(|id| {
                let connection = account.state.model.connection(id);
                connection.is_some_and(|c| c.state.is_disconnected())
            })
        };
        let mut waited = Duration::ZERO;
        while !self.read_account(answered)? && waited < Self::DISCONNECT_WAIT {
            self.platform.sleep(Self::DISCONNECT_POLL).await;
            waited += Self::DISCONNECT_POLL;
        }
        self.read_account(|account| account.state.unrevoked(&ids))
    }

    // --- The account's email --- //

    /// Mails a code to `email`, which `confirm_email` takes.
    async fn set_email(&self, email: String) {
        let Some(me) = self.lock().unlocked.clone() else {
            return;
        };
        let ctx = self.with_me(Some(me));
        let mailed = async {
            let email = check_email(&email, ErrorKind::Email)
                .map_err(TaskError::Other)?;
            let token = ctx.token().await?;
            let request = EmailRequest {
                email: email.clone(),
                flow: None,
            };
            let path = "/account/email/code";
            let mailed =
                ctx.bot
                    .post::<_, FlowResponse>(path, &request, Some(&token));
            let mailed = mailed
                .await
                .map_err(|e| TaskError::in_field(e, ErrorKind::Email));
            let mailed = mailed?;
            Ok::<_, TaskError>(EmailFlow { email, mailed })
        };
        let change = match mailed.await {
            Ok(flow) => {
                let email = flow.email.clone();
                let mail_kept = flow.mailed.mail_kept;
                ctx.lock().email_flow = Some(flow);
                EmailChange::AwaitingCode {
                    email,
                    mail_kept,
                    error: None,
                }
            }
            Err(TaskError::Stopped) => return,
            Err(e) => EmailChange::Refused { error: e.view() },
        };
        ctx.update_account(|account| account.email_change = Some(change));
    }

    /// Makes the address that `set_email` mailed the account's email, once
    /// lexe.bot takes `code` and the password. A wrong code or password, or
    /// a code whose flow ended, awaits another.
    async fn confirm_email(&self, code: Secret, password: Secret) {
        let Some(me) = self.lock().unlocked.clone() else {
            return;
        };
        let ctx = self.with_me(Some(me));
        let Some(flow) = ctx.lock().email_flow.take() else {
            let error = ErrorView::bad_code();
            let refused = Some(EmailChange::Refused { error });
            ctx.update_account(|account| account.email_change = refused);
            return;
        };
        let confirmed = async {
            let stretched = ctx.stretch_with_latest_kdf(password).await?;
            let token = ctx.token().await?;
            let request = SetEmailRequest {
                auth_secret: stretched.auth(),
                code: MailedCode {
                    flow: flow.mailed.flow.clone(),
                    code: code.expose().trim().to_owned(),
                },
            };
            ctx.bot
                .put::<_, Empty>("/account/email", &request, Some(&token))
                .await?;
            Ok::<_, TaskError>(())
        };
        let error = match confirmed.await {
            Ok(()) => {
                // The address as lexe.bot keeps it, normalized.
                let email = match ctx.read_bot_account().await {
                    Ok(found) => found.email,
                    Err(_) => Some(flow.email),
                };
                return ctx.keep_email(email).await;
            }
            Err(TaskError::Stopped) => return,
            Err(e) => e.password_view(),
        };
        let change = match error.kind {
            ErrorKind::BadCode | ErrorKind::BadLogin => {
                let email = flow.email.clone();
                let mail_kept = flow.mailed.mail_kept;
                ctx.lock().email_flow = Some(flow);
                EmailChange::AwaitingCode {
                    email,
                    mail_kept,
                    error: Some(error),
                }
            }
            _ => EmailChange::Refused { error },
        };
        ctx.update_account(|account| account.email_change = Some(change));
    }

    /// Mails another code to the address that `set_email` mailed, as
    /// `resend_code` does. A refusal leaves the last.
    async fn resend_email_code(&self) {
        let Some(me) = self.lock().unlocked.clone() else {
            return;
        };
        let ctx = self.with_me(Some(me));
        let Some(mut flow) = ctx.lock().email_flow.take() else {
            return;
        };
        let request = EmailRequest {
            email: flow.email.clone(),
            flow: Some(flow.mailed.flow.clone()),
        };
        let mailed = async {
            let token = ctx.token().await?;
            let path = "/account/email/code";
            let mailed =
                ctx.bot
                    .post::<_, FlowResponse>(path, &request, Some(&token));
            Ok::<_, TaskError>(mailed.await?)
        };
        let error = match mailed.await {
            Ok(mailed) => {
                flow.mailed = mailed;
                None
            }
            Err(TaskError::Stopped) => return,
            Err(e) => Some(e.view()),
        };
        let change = EmailChange::AwaitingCode {
            email: flow.email.clone(),
            mail_kept: flow.mailed.mail_kept,
            error,
        };
        ctx.lock().email_flow = Some(flow);
        // Unless the code was entered, or the change given up on, meanwhile.
        ctx.update_account(|account| {
            if let Some(EmailChange::AwaitingCode { .. }) = account.email_change
            {
                account.email_change = Some(change);
            }
        });
    }

    /// Removes the account's email, once lexe.bot takes its password, so
    /// that its number alone signs in.
    async fn remove_email(&self, password: Secret) {
        let Some(me) = self.lock().unlocked.clone() else {
            return;
        };
        let ctx = self.with_me(Some(me));
        let removed = async {
            let stretched = ctx.stretch_with_latest_kdf(password).await?;
            let token = ctx.token().await?;
            let request = RemoveEmailRequest {
                auth_secret: stretched.auth(),
            };
            ctx.bot
                .delete_with::<_, Empty>(
                    "/account/email",
                    &request,
                    Some(&token),
                )
                .await?;
            Ok::<_, TaskError>(())
        };
        match removed.await {
            Ok(()) => ctx.keep_email(None).await,
            Err(TaskError::Stopped) => (),
            Err(e) => {
                let error = e.password_view();
                let refused = Some(EmailChange::Refused { error });
                ctx.update_account(|account| account.email_change = refused);
            }
        }
    }

    /// Makes `email` the account's, here and in what the device keeps, which
    /// ends its change and, as on lexe.bot, any refusal of the last.
    async fn keep_email(&self, email: Option<String>) {
        self.update_account(|account| {
            account.email = email.clone();
            account.email_refused = false;
            account.email_change = None;
        });
        if let Err(e) = self.keep_stored_email(email).await {
            self.error(e);
        }
    }

    /// Has the account's task keep `email`, which a read found lexe.bot has,
    /// if the device keeps another, as after a reset or another device's
    /// change. That task changes the kept account one job at a time, so a
    /// keep made here could race one of its, such as a password change's.
    pub(super) fn email_read(&self, email: &Option<String>) {
        let Some(me) = &self.me else {
            return;
        };
        let differs = |kept: &StoredAccount| kept.email != *email;
        if self.lock().account.as_ref().is_some_and(differs) {
            let email = email.clone();
            self.queue(Job::KeepEmail {
                epoch: me.epoch,
                email,
            });
        }
    }

    /// Keeps `email`, which a read of the unlocked account `epoch` names
    /// found, if that account is still unlocked.
    pub(super) async fn keep_read_email(
        &self,
        epoch: u64,
        email: Option<String>,
    ) {
        let me = self.lock().unlocked.clone();
        let Some(me) = me.filter(|me| me.epoch == epoch) else {
            return;
        };
        if let Err(e) = self.with_me(Some(me)).keep_stored_email(email).await {
            tracing::warn!("Couldn't keep the account's email: {e}");
        }
    }

    /// Keeps `email` as the email of the account the device keeps, unless
    /// it has it.
    async fn keep_stored_email(
        &self,
        email: Option<String>,
    ) -> Result<(), TaskError> {
        let Some(account) = self.lock().account.clone() else {
            return Ok(());
        };
        if account.email == email {
            return Ok(());
        }
        self.keep_account(&StoredAccount { email, ..account }).await
    }

    // --- Helpers --- //

    /// Clears what a failed clear left on the device: the account it
    /// forgot as deleted, reset or given a new password, with its replica
    /// and outbox. Signing up, in or recovering runs this before keeping
    /// anything, so that no account is kept over another's.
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
        Ok(Stretched::new(stretched))
    }

    /// Stretches `password` for a request that asks it again. Another device
    /// may have changed the password, so the kdf is the one lexe.bot has now.
    async fn stretch_with_latest_kdf(
        &self,
        password: Secret,
    ) -> Result<Stretched, TaskError> {
        let number = self.read_account(|account| account.number)?;
        let request = LoginStartRequest::Account(number);
        let start = self
            .bot
            .post::<_, LoginStartResponse>("/login/start", &request, None)
            .await?;
        self.stretch(password, start.kdf).await
    }

    /// A bearer token for `keys`, which aren't the client's yet, ended once
    /// dropped.
    async fn token_for(
        &self,
        keys: &Keys,
    ) -> Result<ScopedToken<'_>, TaskError> {
        let signed = auth_request(&keys.account, self.now_secs());
        let response = self
            .bot
            .post::<_, AuthResponse>("/auth", &signed, None)
            .await?;
        Ok(ScopedToken {
            ctx: self,
            token: response.token,
        })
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
    account.parse::<AccountNumber>().map_err(|e| {
        TaskError::Other(ErrorView::new(
            ErrorKind::AccountNumber,
            e.to_string(),
        ))
    })
}
