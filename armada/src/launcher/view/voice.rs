use super::menu::{Entry, Value};
use super::{Action, Launcher, settings, tr, tr_format};
use crate::launcher::{SpeechDownload, addons::VoicePage};
use crate::speech::{self, Language, Status};

pub(super) const CATALOG_HELP: &str =
    "Choose a spoken language and dictate in WoW. Works with or without Respec enhancements.";
const SPOKEN_LANGUAGE: &str = "Spoken language";
const DOWNLOAD: &str = "Download and enable (60 MB)";

fn language_label(language: Language) -> &'static str {
    match language {
        Language::Korean => tr("Korean"),
        Language::Chinese => tr("Chinese"),
        _ => language.label(),
    }
}

pub(super) fn title(page: VoicePage) -> &'static str {
    match page {
        VoicePage::Options => "Respec Voice",
        VoicePage::Languages => tr(SPOKEN_LANGUAGE),
        VoicePage::ConfirmDownload(language) => language_label(language),
    }
}

pub(super) fn value(download: &SpeechDownload) -> Value<'static> {
    let caption = match download {
        SpeechDownload::Downloading(..) => "Downloading…",
        SpeechDownload::Failed(..) => "Download failed",
        SpeechDownload::Idle => match speech::status() {
            Status::Missing => "Model required",
            Status::Disabled => "Off",
            Status::Ready => "On",
            Status::Custom => "Custom model",
        },
    };
    Value::Text(tr(caption).into())
}

pub(super) fn rows(page: VoicePage, download: &SpeechDownload) -> Vec<Entry<'static>> {
    let current = speech::language();
    match page {
        VoicePage::Languages => Language::ALL
            .into_iter()
            .map(|language| {
                Entry::new(
                    language_label(language),
                    Action::SelectSpeechLanguage(language),
                )
                .current(language == current)
            })
            .collect(),
        VoicePage::ConfirmDownload(language) => {
            vec![Entry::new(DOWNLOAD, Action::DownloadSpeechModel(language))]
        }
        VoicePage::Options => {
            let mut language = Entry::new(SPOKEN_LANGUAGE, Action::SpokenLanguage)
                .with_value(language_label(current));
            if let SpeechDownload::Downloading(target, _) = *download {
                let mut progress = Entry::new("Downloading…", Action::DownloadSpeechModel(target))
                    .with_value(language_label(target));
                language.enabled = false;
                progress.enabled = false;
                return vec![language, progress];
            }
            let mut rows = vec![language];
            let status = speech::status();
            if let SpeechDownload::Failed(target, _) = *download {
                rows.push(
                    Entry::new("Try again (60 MB)", Action::DownloadSpeechModel(target))
                        .with_value(language_label(target)),
                );
            } else if status == Status::Missing {
                rows.push(Entry::new(DOWNLOAD, Action::DownloadSpeechModel(current)));
            }
            if matches!(status, Status::Ready | Status::Disabled) {
                rows.extend(settings::toggle(
                    Action::SetVoiceEnabled,
                    status == Status::Ready,
                ));
            }
            rows
        }
    }
}

pub(super) fn help(launcher: &Launcher, page: VoicePage) -> (String, bool) {
    if let Some(error) = &launcher.settings_error {
        return (error.clone(), true);
    }
    let hint = match page {
        VoicePage::Languages => {
            let Some(Action::SelectSpeechLanguage(language)) = launcher.focused_action() else {
                unreachable!()
            };
            let status = speech::status_for(language);
            if status == Status::Custom {
                return (
                    tr("Choose a language supported by your custom model.").into(),
                    false,
                );
            }
            let availability = if status == Status::Missing {
                "Requires a 60 MB download. Select to review."
            } else {
                "Available offline."
            };
            format!(
                "{}\n{}",
                tr(availability),
                tr("English uses Whisper base.en. The other languages share Whisper base.")
            )
        }
        VoicePage::ConfirmDownload(language) => tr_format(
            "Download the model for {language}? Respec Voice will switch languages and turn on when the download finishes.",
            &[("language", &language_label(language))],
        ),
        VoicePage::Options => {
            match &launcher.speech_download {
                SpeechDownload::Downloading(..) => {
                    return (tr(
                        "You can leave this page. Wait for the download to finish before selecting Play."
                    ).into(), false);
                }
                SpeechDownload::Failed(_, error)
                    if matches!(
                        launcher.focused_action(),
                        Some(Action::DownloadSpeechModel(_))
                    ) =>
                {
                    return (
                        tr_format(
                            "Could not download the speech model. {error}",
                            &[("error", error)],
                        ),
                        true,
                    );
                }
                _ => {}
            }
            let status = match speech::status() {
                Status::Missing => {
                    tr("Download the model to turn on Respec Voice. Play installs the add-on.")
                        .into()
                }
                Status::Disabled => {
                    tr("Turn on Respec Voice, then select Play to install the add-on.").into()
                }
                Status::Ready => tr_format(
                    "Dictation runs on this device ({backend}). Changes apply on Play.",
                    &[("backend", &speech::backend())],
                ),
                Status::Custom => tr_format(
                    "Respec Voice uses the model set by DSF_WHISPER_MODEL ({backend}).",
                    &[("backend", &speech::backend())],
                ),
            };
            format!(
                "{status}\n{}",
                tr(
                    "By default, hold the left bumper, then the left face button. Say “slash wave” for /wave. Release both to review."
                )
            )
        }
    };
    (hint, false)
}
