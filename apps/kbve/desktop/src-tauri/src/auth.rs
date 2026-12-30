use erust::supabase::Session;
use erust::tauri as ebridge;
pub use kbve_desktop_core::auth::{init, Access, Auth};
use kbve_desktop_core::auth::{
    listen, owner_discord_id, stop_loopback, NoOwner, Refreshed, SessionDto,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

/// Event saying Supabase ended the session outside a refresh.
pub const ENDED_EVENT: &str = "auth://ended";

/// The signed-in owner's Discord user id; None while waiting for a usable token.
/// With `account`, only while that KBVE user is the one signed in.
pub async fn owner_id(app: &AppHandle, account: Option<&str>) -> Result<Option<String>, String> {
    let auth = app.state::<Auth>();
    let id = owner_discord_id(&auth).await.map_err(|e| match e {
        NoOwner::Ended => {
            let _ = app.emit(ENDED_EVENT, ());
            "Your sign-in is no longer valid. Sign in again.".to_string()
        }
        NoOwner::Unread(e) => e,
    })?;
    if account.is_some_and(|account| !auth.is_for(account)) {
        return Err("Another account is signed in now".into());
    }
    Ok(id)
}

async fn learn_owner(app: &AppHandle) {
    match owner_id(app, None).await {
        Ok(Some(_)) => log::info!("owner Discord id known"),
        Ok(None) => log::info!("owner Discord id not learned yet: waiting for a connection"),
        Err(e) => log::info!("owner Discord id not learned: {e}"),
    }
}

/// Installs `session`, then learns the owner's Discord id and warms the voice, off the caller.
fn take_up(app: &AppHandle, session: Session) {
    let app = app.clone();
    let session = app.state::<Auth>().install(Some(session));
    tauri::async_runtime::spawn(async move {
        let auth = app.state::<Auth>();
        learn_owner(&app).await;
        if auth.signed_in().is_none_or(|held| held.session != session) {
            return;
        }
        let _ =
            tauri::async_runtime::spawn_blocking(move || crate::local_tts::warm_voice(&app)).await;
    });
}

#[tauri::command]
#[specta::specta]
pub fn auth_authorize_url(provider: String, redirect_to: String, auth: State<'_, Auth>) -> String {
    auth.authorize_url(&provider, &redirect_to)
}

#[tauri::command]
#[specta::specta]
pub async fn auth_complete(
    app: AppHandle,
    callback_url: String,
    auth: State<'_, Auth>,
) -> Result<SessionDto, String> {
    let config = auth.config().clone();
    let session = tauri::async_runtime::spawn_blocking(move || {
        ebridge::complete_oauth_blocking(&config, &callback_url)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    take_up(&app, session.clone());
    Ok(session.into())
}

#[tauri::command]
#[specta::specta]
pub fn auth_session(auth: State<'_, Auth>) -> Option<SessionDto> {
    auth.session().map(SessionDto::from)
}

#[tauri::command]
#[specta::specta]
pub fn auth_restore(app: AppHandle, session: SessionDto) {
    take_up(&app, session.into());
}

#[tauri::command]
#[specta::specta]
pub async fn auth_refresh(app: AppHandle, auth: State<'_, Auth>) -> Result<Refreshed, String> {
    let asking = auth.inner().clone();
    let answer = tauri::async_runtime::spawn_blocking(move || asking.refresh())
        .await
        .map_err(|e| e.to_string())?;
    if matches!(answer, Ok(Refreshed::Fresh { .. })) {
        tauri::async_runtime::spawn(async move { learn_owner(&app).await });
    }
    answer
}

#[tauri::command]
#[specta::specta]
pub fn auth_sign_out(auth: State<'_, Auth>) {
    auth.install(None);
}

/// Event carrying an OAuth callback URL caught by [`auth_loopback`].
pub const LOOPBACK_EVENT: &str = "auth://callback";
/// Listens on 127.0.0.1 for the provider's redirect and returns the URL to send
/// it to. Works where `kbve-desktop://` cannot: `tauri dev`, and browsers that
/// block custom schemes.
#[tauri::command]
#[specta::specta]
pub fn auth_loopback(app: AppHandle) -> Result<String, String> {
    listen(move |url| {
        let _ = app.emit(LOOPBACK_EVENT, url);
    })
}

const DEEP_LINK_REDIRECT: &str = "kbve-desktop://auth/callback";

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WebSession {
    Unsupported,
    Cancelled,
    Done { url: String },
}

/// Signs in through macOS's system auth sheet, which shares Safari's cookies and
/// never opens a private window. `Unsupported` elsewhere, or when the sheet cannot start.
#[tauri::command]
#[specta::specta]
pub async fn auth_web_session(
    app: AppHandle,
    provider: String,
    auth: State<'_, Auth>,
) -> Result<WebSession, String> {
    #[cfg(target_os = "macos")]
    {
        let url = auth.authorize_url(&provider, DEEP_LINK_REDIRECT);
        sheet::run(&app, url).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, provider, auth, DEEP_LINK_REDIRECT);
        Ok(WebSession::Unsupported)
    }
}

#[tauri::command]
#[specta::specta]
pub fn auth_web_session_cancel(app: AppHandle) {
    stop_loopback();
    #[cfg(target_os = "macos")]
    sheet::cancel(&app);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

#[cfg(target_os = "macos")]
mod sheet {
    use super::WebSession;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{
        define_class, msg_send, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
    };
    use objc2_app_kit::NSWindow;
    use objc2_authentication_services::{
        ASWebAuthenticationPresentationContextProviding, ASWebAuthenticationSession,
    };
    use objc2_foundation::{NSError, NSObject, NSObjectProtocol, NSString, NSURL};
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};
    use tauri::{AppHandle, Manager};
    use tokio::sync::oneshot;

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Retained<NSWindow>]
        struct Anchor;

        unsafe impl NSObjectProtocol for Anchor {}

        unsafe impl ASWebAuthenticationPresentationContextProviding for Anchor {
            #[unsafe(method_id(presentationAnchorForWebAuthenticationSession:))]
            fn anchor(&self, _session: &ASWebAuthenticationSession) -> Retained<NSWindow> {
                self.ivars().clone()
            }
        }
    );

    impl Anchor {
        fn new(mtm: MainThreadMarker, window: Retained<NSWindow>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(window);
            unsafe { msg_send![super(this), init] }
        }
    }

    thread_local! {
        // The session holds its provider weakly, so both live here until replaced.
        static ACTIVE: RefCell<Option<(Retained<ASWebAuthenticationSession>, Retained<Anchor>)>> =
            const { RefCell::new(None) };
    }

    type Reply = Result<WebSession, String>;

    pub async fn run(app: &AppHandle, url: String) -> Reply {
        let window = app
            .get_webview_window("main")
            .ok_or("main window is gone")?;
        let ns_window = window.ns_window().map_err(|e| e.to_string())? as usize;
        let (tx, rx) = oneshot::channel::<Reply>();
        app.run_on_main_thread(move || {
            let reply = start(ns_window, &url, tx);
            if let Err((tx, e)) = reply {
                let _ = tx.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;
        rx.await.map_err(|e| e.to_string())?
    }

    pub fn cancel(app: &AppHandle) {
        let _ = app.run_on_main_thread(|| {
            if let Some((session, _)) = ACTIVE.with(|a| a.borrow_mut().take()) {
                unsafe { session.cancel() };
            }
        });
    }

    fn start(
        ns_window: usize,
        url: &str,
        tx: oneshot::Sender<Reply>,
    ) -> Result<(), (oneshot::Sender<Reply>, String)> {
        let Some(mtm) = MainThreadMarker::new() else {
            return Err((tx, "not on the main thread".into()));
        };
        let Some(nsurl) = NSURL::URLWithString(&NSString::from_str(url)) else {
            return Err((tx, format!("bad authorize url: {url}")));
        };
        // SAFETY: tauri hands back the live NSWindow of the main window.
        let Some(window) = (unsafe { Retained::retain(ns_window as *mut NSWindow) }) else {
            return Err((tx, "main window has no NSWindow".into()));
        };

        if let Some((old, _)) = ACTIVE.with(|a| a.borrow_mut().take()) {
            unsafe { old.cancel() };
        }

        let tx = Arc::new(Mutex::new(Some(tx)));
        let reply_to = tx.clone();
        let done = RcBlock::new(move |callback: *mut NSURL, error: *mut NSError| {
            let Some(tx) = reply_to.lock().ok().and_then(|mut t| t.take()) else {
                return;
            };
            let reply = match unsafe { (callback.as_ref(), error.as_ref()) } {
                (Some(u), _) => match u.absoluteString() {
                    Some(s) => Ok(WebSession::Done { url: s.to_string() }),
                    None => Err("sign-in returned an empty url".into()),
                },
                // ASWebAuthenticationSessionErrorCodeCanceledLogin
                (None, Some(e)) if e.code() == 1 => Ok(WebSession::Cancelled),
                (None, Some(e)) => Err(e.localizedDescription().to_string()),
                (None, None) => Ok(WebSession::Cancelled),
            };
            let _ = tx.send(reply);
        });

        let anchor = Anchor::new(mtm, window);
        let scheme = NSString::from_str("kbve-desktop");
        // initWithURL:callback: needs macOS 14.4; the scheme form covers 10.15 up.
        #[allow(deprecated)]
        let session = unsafe {
            ASWebAuthenticationSession::initWithURL_callbackURLScheme_completionHandler(
                ASWebAuthenticationSession::alloc(),
                &nsurl,
                Some(&scheme),
                RcBlock::as_ptr(&done),
            )
        };
        unsafe {
            session.setPresentationContextProvider(Some(ProtocolObject::from_ref(&*anchor)));
            session.setPrefersEphemeralWebBrowserSession(false);
        }
        if !unsafe { session.start() } {
            if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
                let _ = tx.send(Ok(WebSession::Unsupported));
            }
            return Ok(());
        }
        ACTIVE.with(|a| *a.borrow_mut() = Some((session, anchor)));
        Ok(())
    }
}
