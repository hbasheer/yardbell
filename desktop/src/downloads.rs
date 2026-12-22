use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::webview::{DownloadEvent, Webview};
use tauri::{AppHandle, Manager};
use url::Url;

use crate::main_window;
use crate::notify::{self, Note, Target};
use crate::windows::{self, Link};

#[derive(Default)]
pub struct Downloads(Mutex<Vec<(Url, PathBuf)>>);

impl Downloads {
    fn remember(&self, url: Url, path: PathBuf) {
        self.0.lock().unwrap().push((url, path));
    }

    fn take(&self, url: &Url) -> Option<PathBuf> {
        let mut waiting = self.0.lock().unwrap();
        let at = waiting.iter().position(|(asked, _)| asked == url)?;
        Some(waiting.remove(at).1)
    }
}

pub fn on_download(webview: &Webview, event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => requested(webview, url, destination),
        DownloadEvent::Finished { url, success, .. } => {
            finished(webview, &url, success);
            true
        }
        _ => true,
    }
}

fn requested(webview: &Webview, url: Url, destination: &mut PathBuf) -> bool {
    let app = webview.app_handle();
    let Some(folder) = saving_folder(app, url.as_str()) else {
        return false;
    };
    *destination = save_to(destination, &folder);
    app.state::<Downloads>().remember(url, destination.clone());
    true
}

fn finished(webview: &Webview, url: &Url, saved: bool) {
    let app = webview.app_handle();
    if let Some(path) = app.state::<Downloads>().take(url) {
        tell(app, &path, saved);
    }
}

#[cfg(target_os = "linux")]
pub fn watch(app: &AppHandle, dashboard: &Webview) {
    use std::sync::Once;
    use webkit2gtk::{WebContextExt, WebViewExt};

    // The context outlives the window, so connecting again for a dashboard built after a sign-in
    // would tell each download twice.
    static WATCHING: Once = Once::new();
    let app = app.clone();
    let reached = dashboard.with_webview(move |webview| {
        let Some(context) = webview.inner().context() else {
            eprintln!("yardbell: can't watch downloads: the dashboard has no web context");
            return;
        };
        WATCHING.call_once(|| {
            context.connect_download_started(move |_, download| started(&app, download));
        });
    });
    if let Err(e) = reached {
        eprintln!("yardbell: can't watch downloads: {e}");
    }
}

#[cfg(not(target_os = "linux"))]
pub fn watch(_app: &AppHandle, _dashboard: &Webview) {}

#[cfg(target_os = "linux")]
fn started(app: &AppHandle, download: &webkit2gtk::Download) {
    use std::cell::Cell;
    use std::rc::Rc;
    use webkit2gtk::{DownloadExt, URIRequestExt, URIResponseExt};

    let uri = download.request().and_then(|request| request.uri());
    let Some(folder) = uri.and_then(|uri| saving_folder(app, &uri)) else {
        download.cancel();
        return;
    };
    let failed = Rc::new(Cell::new(false));
    download.connect_failed({
        let failed = failed.clone();
        move |_, _| failed.set(true)
    });
    let app = app.clone();
    download.connect_finished(move |download| {
        let destination = download.destination();
        let suggested = download
            .response()
            .and_then(|response| response.suggested_filename());
        let path = noted_path(destination.as_deref(), suggested.as_deref(), &folder);
        tell(&app, &path, !failed.get());
    });
}

fn saving_folder(app: &AppHandle, uri: &str) -> Option<PathBuf> {
    if !may_save(windows::live_server(app).as_deref(), uri) {
        return None;
    }
    match app.path().download_dir() {
        Ok(folder) => Some(folder),
        Err(e) => {
            eprintln!("yardbell: can't find the Downloads folder to save {uri}: {e}");
            None
        }
    }
}

fn tell(app: &AppHandle, path: &Path, saved: bool) {
    let app = app.clone();
    notify::show(note(path, saved), move |_| {
        if let Err(e) = main_window::reveal(&app) {
            eprintln!("yardbell: can't open the window for a notification: {e}");
        }
    });
}

fn may_save(server: Option<&str>, uri: &str) -> bool {
    let (Some(server), Ok(url)) = (server, Url::parse(uri)) else {
        return false;
    };
    allowed(server, &url)
}

fn allowed(server: &str, url: &Url) -> bool {
    if !matches!(url.scheme(), "blob" | "data") {
        return matches!(windows::classify(server, url), Link::Page);
    }
    // Sandboxed diagram frames make blob:null URLs, and a data: URL's origin is always opaque.
    let origin = url.origin();
    !origin.is_tuple() || Url::parse(server).is_ok_and(|server| server.origin() == origin)
}

fn save_to(proposed: &Path, folder: &Path) -> PathBuf {
    let in_downloads = proposed.is_absolute() && proposed.parent() == Some(folder);
    match proposed.file_name() {
        Some(_) if in_downloads => proposed.to_path_buf(),
        Some(name) => untaken(folder, name),
        None => untaken(folder, OsStr::new("download")),
    }
}

fn untaken(folder: &Path, name: &OsStr) -> PathBuf {
    let path = folder.join(name);
    if !path.exists() {
        return path;
    }
    let name = Path::new(name);
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy()))
        .unwrap_or_default();
    let mut n = 1;
    loop {
        let path = folder.join(format!("{stem} ({n}){extension}"));
        if !path.exists() {
            return path;
        }
        n += 1;
    }
}

#[cfg(any(target_os = "linux", test))]
fn noted_path(destination: Option<&str>, suggested: Option<&str>, folder: &Path) -> PathBuf {
    if let Some(destination) = destination {
        return PathBuf::from(destination);
    }
    let name = suggested.map(Path::new).and_then(Path::file_name);
    folder.join(name.unwrap_or(OsStr::new("download")))
}

fn note(path: &Path, saved: bool) -> Note {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let (title, body) = if saved {
        let folder = path.parent().unwrap_or(Path::new(""));
        (format!("Saved {name}"), format!("In {}", folder.display()))
    } else {
        (
            format!("Could not save {name}"),
            "The download did not finish. Try again.".to_string(),
        )
    };
    Note {
        title,
        body,
        open: Target::Main,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SERVER: &str = "http://100.101.7.20:4100";
    const NAME: &str = "yardbell-activity-2026-12-22.jsonl";

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn only_the_servers_own_pages_may_download() {
        for page in [
            "/api/activity/export?range=7",
            "/api/activity/export?range=all&place=acme%2Fquokka&q=%239041",
        ] {
            assert!(allowed(SERVER, &url(&format!("{SERVER}{page}"))), "{page}");
        }
        for made_by_a_page in [
            "blob:http://100.101.7.20:4100/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
            "blob:null/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
            "data:application/x-ndjson,{}",
        ] {
            assert!(allowed(SERVER, &url(made_by_a_page)), "{made_by_a_page}");
        }
        for link in [
            "http://100.101.7.20:4100/term/devbox/s1",
            "http://100.101.7.20:5173/api/activity/export?range=7",
            "https://100.101.7.20:4100/api/activity/export?range=7",
            "https://example.com/yardbell-activity.jsonl",
            "blob:https://example.com/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
            "blob:http://100.101.7.20:5173/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
            "blob:https://100.101.7.20:4100/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
            "tauri://localhost/launch.html",
            "file:///etc/passwd",
            "about:blank",
        ] {
            assert!(!allowed(SERVER, &url(link)), "{link}");
        }
    }

    #[test]
    fn a_download_needs_the_live_server_and_an_address_on_it() {
        let export = format!("{SERVER}/api/activity/export?range=7");
        for uri in [
            export.as_str(),
            "blob:http://100.101.7.20:4100/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
            "blob:null/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
            "data:text/plain,hi",
        ] {
            assert!(may_save(Some(SERVER), uri), "{uri}");
            assert!(!may_save(None, uri), "signed out: {uri}");
        }
        assert!(
            !may_save(Some("http://127.0.0.1:41234"), &export),
            "the pages moved to another address"
        );
        for uri in [
            "",
            "not an address",
            "/api/activity/export?range=7",
            "blob:https://example.com/6f1c2d0e-8b7a-4f43-9d1e-2a5b7c9e0f11",
        ] {
            assert!(!may_save(Some(SERVER), uri), "{uri}");
        }
    }

    #[test]
    fn a_proposed_path_in_downloads_is_kept() {
        let downloads = tempfile::tempdir().unwrap();
        let folder = downloads.path();
        for name in [NAME, "yardbell-activity-2026-12-22 (1).jsonl"] {
            let proposed = folder.join(name);
            assert_eq!(save_to(&proposed, folder), proposed, "{name}");
        }
    }

    #[test]
    fn any_other_path_moves_into_downloads_without_overwriting() {
        let downloads = tempfile::tempdir().unwrap();
        let folder = downloads.path();
        let elsewhere = tempfile::tempdir().unwrap();
        assert_eq!(
            save_to(&elsewhere.path().join(NAME), folder),
            folder.join(NAME)
        );
        assert_eq!(save_to(Path::new(NAME), folder), folder.join(NAME));
        fs::write(folder.join(NAME), "kept").unwrap();
        assert_eq!(
            save_to(&elsewhere.path().join(NAME), folder),
            folder.join("yardbell-activity-2026-12-22 (1).jsonl")
        );
        fs::write(
            folder.join("yardbell-activity-2026-12-22 (1).jsonl"),
            "kept",
        )
        .unwrap();
        for proposed in [
            folder.join("..").join(NAME),
            folder.join("inner").join(NAME),
        ] {
            assert_eq!(
                save_to(&proposed, folder),
                folder.join("yardbell-activity-2026-12-22 (2).jsonl"),
                "{}",
                proposed.display()
            );
        }
        assert_eq!(save_to(&folder.join(".."), folder), folder.join("download"));
        assert_eq!(fs::read_to_string(folder.join(NAME)).unwrap(), "kept");
    }

    #[test]
    fn each_download_is_told_once() {
        let downloads = Downloads::default();
        let week = url(&format!("{SERVER}/api/activity/export?range=7"));
        let month = url(&format!("{SERVER}/api/activity/export?range=30"));
        let folder = Path::new("/home/user/Downloads");
        let first = folder.join(NAME);
        let second = folder.join("yardbell-activity-2026-12-22 (1).jsonl");
        downloads.remember(week.clone(), first.clone());
        downloads.remember(month.clone(), second.clone());
        assert_eq!(downloads.take(&week), Some(first.clone()));
        assert_eq!(downloads.take(&week), None, "a repeat is told nothing");
        assert_eq!(downloads.take(&month), Some(second.clone()));
        downloads.remember(week.clone(), first.clone());
        downloads.remember(week.clone(), second.clone());
        assert_eq!(downloads.take(&week), Some(first));
        assert_eq!(downloads.take(&week), Some(second));
        assert_eq!(downloads.take(&week), None);
    }

    #[test]
    fn the_note_says_where_the_file_went_or_that_it_failed() {
        let folder = Path::new("/home/user/Downloads");
        assert_eq!(
            note(&folder.join(NAME), true),
            Note {
                title: format!("Saved {NAME}"),
                body: "In /home/user/Downloads".into(),
                open: Target::Main,
            }
        );
        assert_eq!(
            note(&folder.join("yardbell-activity-2026-12-22 (1).jsonl"), true).title,
            "Saved yardbell-activity-2026-12-22 (1).jsonl"
        );
        assert_eq!(
            note(&folder.join(NAME), false),
            Note {
                title: format!("Could not save {NAME}"),
                body: "The download did not finish. Try again.".into(),
                open: Target::Main,
            }
        );
    }

    #[test]
    fn the_note_names_where_the_file_went_or_was_meant_to_go() {
        let folder = Path::new("/home/user/Downloads");
        let numbered = folder.join("yardbell-activity-2026-12-22 (1).jsonl");
        let destination = numbered.to_str();
        assert_eq!(noted_path(destination, Some(NAME), folder), numbered);
        assert_eq!(noted_path(None, Some(NAME), folder), folder.join(NAME));
        for suggested in [None, Some(""), Some("..")] {
            assert_eq!(
                noted_path(None, suggested, folder),
                folder.join("download"),
                "{suggested:?}"
            );
        }
        assert_eq!(
            noted_path(None, Some(&format!("../../{NAME}")), folder),
            folder.join(NAME)
        );
    }
}
