//! Разбор аргументов командной строки.

use std::path::PathBuf;

/// Внутренняя команда установки обновления: новый exe ждёт выхода старого
/// процесса `pid`, заменяет `target` и запускает его (`show` — показать окно).
#[derive(Debug, Clone, PartialEq)]
pub struct ApplyUpdate {
    pub pid: u32,
    pub target: PathBuf,
    pub show: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cli {
    pub video: Option<PathBuf>,
    pub minimized: bool,
    /// `--show`: показать окно при запуске даже при `start_minimized` в настройках.
    pub show: bool,
    pub exit: bool,
    pub version: bool,
    pub help: bool,
    pub apply_update: Option<ApplyUpdate>,
    /// `--next`: следующее обои (у запущенного экземпляра или плейлиста).
    pub next: bool,
    /// `--previous`: предыдущие обои.
    pub previous: bool,
    /// `--force`: принудительно перепривязать обои к рабочему столу и показать.
    pub force: bool,
    /// `--playlist <id>`: запустить плейлист по id из `playlists.json`.
    pub playlist: Option<String>,
}

/// Аргументы без имени программы.
pub fn parse_args<I>(args: I) -> Cli
where
    I: IntoIterator<Item = String>,
{
    let mut cli = Cli::default();
    let mut show = false;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--minimized" | "-m" => cli.minimized = true,
            "--exit" => cli.exit = true,
            "--version" | "-V" => cli.version = true,
            "--help" | "-h" => cli.help = true,
            "--show" => show = true,
            "--next" => cli.next = true,
            "--previous" | "--prev" => cli.previous = true,
            "--force" | "--apply" => cli.force = true,
            "--playlist" => {
                if let Some(v) = it.next() {
                    let s = v.trim().trim_matches('"').to_string();
                    if !s.is_empty() {
                        cli.playlist = Some(s);
                    }
                }
            }
            _ if arg.starts_with("--playlist=") => {
                let s = arg["--playlist=".len()..]
                    .trim()
                    .trim_matches('"')
                    .to_string();
                if !s.is_empty() {
                    cli.playlist = Some(s);
                }
            }
            "--apply-update" => {
                let pid = it.next().and_then(|v| v.trim().parse::<u32>().ok());
                let target = it.next().map(|v| PathBuf::from(v.trim().trim_matches('"')));
                if let (Some(pid), Some(target)) = (pid, target) {
                    if !target.as_os_str().is_empty() {
                        cli.apply_update = Some(ApplyUpdate {
                            pid,
                            target,
                            show: false,
                        });
                    }
                }
            }
            "--video" => {
                if let Some(v) = it.next() {
                    cli.video = clean_path(&v);
                }
            }
            _ if arg.starts_with("--video=") => {
                cli.video = clean_path(&arg["--video=".len()..]);
            }
            _ if arg.starts_with('-') => {
                // Неизвестные флаги не ломают запуск: приложение просто их игнорирует.
            }
            _ => {
                if cli.video.is_none() {
                    cli.video = clean_path(&arg);
                }
            }
        }
    }
    cli.show = show;
    if let Some(a) = &mut cli.apply_update {
        a.show = show;
    }
    cli
}

fn clean_path(raw: &str) -> Option<PathBuf> {
    let s = raw.trim().trim_matches('"').trim();
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Cli {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn empty_args() {
        assert_eq!(p(&[]), Cli::default());
    }

    #[test]
    fn video_with_spaces_as_separate_value() {
        let c = p(&["--video", r"C:\Мои видео\обои с пробелами.mp4"]);
        assert_eq!(
            c.video.unwrap(),
            PathBuf::from(r"C:\Мои видео\обои с пробелами.mp4")
        );
        assert!(!c.minimized && !c.exit);
    }

    #[test]
    fn video_equals_form_and_quotes() {
        let c = p(&["--video=\"D:\\roll 24.mp4\""]);
        assert_eq!(c.video.unwrap(), PathBuf::from(r"D:\roll 24.mp4"));
        let c = p(&["--video="]);
        assert!(c.video.is_none());
    }

    #[test]
    fn positional_video_and_flags() {
        let c = p(&["--minimized", r"D:\roll.mp4", "--exit"]);
        assert_eq!(c.video.unwrap(), PathBuf::from(r"D:\roll.mp4"));
        assert!(c.minimized);
        assert!(c.exit);
    }

    #[test]
    fn unknown_flags_are_ignored() {
        let c = p(&["--unknown", "value", "--video", r"D:\a.mp4"]);
        assert_eq!(c.video.unwrap(), PathBuf::from(r"D:\a.mp4"));
        let c = p(&["--unknown"]);
        assert_eq!(c, Cli::default());
    }

    #[test]
    fn show_flag_requests_visible_start() {
        assert!(p(&["--show"]).show);
        assert!(!p(&[]).show);
        assert!(!p(&["--minimized"]).show);
        assert!(p(&["--minimized", "--show"]).show);
    }

    #[test]
    fn version_and_help() {
        assert!(p(&["--version"]).version);
        assert!(p(&["-V"]).version);
        assert!(p(&["--help"]).help);
        assert!(p(&["-h"]).help);
    }

    #[test]
    fn video_without_value_is_ignored() {
        let c = p(&["--video"]);
        assert!(c.video.is_none());
    }

    #[test]
    fn transport_and_playlist_args() {
        let c = p(&["--next"]);
        assert!(c.next && !c.previous);
        let c = p(&["--previous"]);
        assert!(c.previous && !c.next);
        let c = p(&["--playlist", "pl-2"]);
        assert_eq!(c.playlist.as_deref(), Some("pl-2"));
        let c = p(&["--playlist=pl-3"]);
        assert_eq!(c.playlist.as_deref(), Some("pl-3"));
        assert!(p(&["--playlist"]).playlist.is_none());
        assert!(p(&["--playlist="]).playlist.is_none());
        assert!(p(&["--force"]).force);
        assert!(p(&["--apply"]).force);
        assert!(!p(&["--next"]).force);
    }

    #[test]
    fn apply_update_helper_args() {
        let c = p(&[
            "--apply-update",
            "1234",
            r"D:\Apps\WBS Live Wallpaper\wbs-live-wallpaper.exe",
            "--show",
        ]);
        let a = c.apply_update.unwrap();
        assert_eq!(a.pid, 1234);
        assert_eq!(
            a.target,
            PathBuf::from(r"D:\Apps\WBS Live Wallpaper\wbs-live-wallpaper.exe")
        );
        assert!(a.show);
        // Без --show окно после перезапуска не показывается.
        let c = p(&["--apply-update", "7", r"D:\w.exe"]);
        assert!(!c.apply_update.unwrap().show);
        // Некорректные аргументы не роняют разбор.
        assert!(p(&["--apply-update", "abc", r"D:\w.exe"])
            .apply_update
            .is_none());
        assert!(p(&["--apply-update"]).apply_update.is_none());
    }
}
