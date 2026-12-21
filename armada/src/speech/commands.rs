const PUNCTUATION: &[char] = &[
    '.', ',', ':', ';', '!', '?', '…', '。', '，', '：', '；', '！', '？', '、',
];

fn spoken_slash<'a>(text: &'a str, language: &str) -> Option<&'a str> {
    let aliases: &[&str] = match language {
        "en" => &["forward slash"],
        "de" => &["schrägstrich"],
        "fr" => &["barre oblique"],
        "es" => &["barra diagonal"],
        "pt" => &["barra diagonal", "barra oblíqua"],
        "it" => &["barra obliqua"],
        "zh" => &["斜杠", "斜槓"],
        "ko" => &["슬래시"],
        "ru" => &["слеш", "слэш"],
        _ => &[],
    };
    std::iter::once("slash")
        .chain(aliases.iter().copied())
        .find_map(|keyword| {
            let (prefix, rest) = text.split_at_checked(keyword.len())?;
            let rest = rest.trim_start_matches(PUNCTUATION);
            let joined = language == "zh" && keyword != "slash";
            (prefix.to_lowercase() == keyword && (joined || rest.starts_with(' '))).then_some(rest)
        })
}

pub(super) fn normalize(words: String, language: &str) -> String {
    let text = words.trim_matches(' ');
    let Some(command) = text
        .strip_prefix(['/', '／'])
        .or_else(|| spoken_slash(text, language))
    else {
        return words;
    };
    let command = command.trim_start_matches(' ');
    let (verb, args) = command.split_at(command.find(' ').unwrap_or(command.len()));
    let verb = verb.trim_end_matches(PUNCTUATION);
    if !verb.starts_with(char::is_alphanumeric) {
        return words;
    }
    let args = args.trim_start_matches(' ');
    if args.is_empty() {
        return format!("/{verb}");
    }
    format!("/{verb} {}", command_arguments(verb, args))
}

fn command_arguments(verb: &str, args: &str) -> String {
    match verb.to_ascii_lowercase().as_str() {
        "invite" | "inv" | "follow" | "f" | "target" | "tar" | "targetexact" => {
            args.trim_end_matches(PUNCTUATION).into()
        }
        "whisper" | "w" | "tell" | "t" => {
            let (name, message) = args.split_at(args.find(' ').unwrap_or(args.len()));
            format!("{}{message}", name.trim_end_matches(PUNCTUATION))
        }
        _ => args.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_keep_their_arguments_and_accept_addons_and_chat_channels() {
        for (words, expected) in [
            ("Slash wave.", "/wave"),
            ("  SLASH, dance!  ", "/dance"),
            ("Forward slash: invite Ada-Realm", "/invite Ada-Realm"),
            ("Slash invite Aurora.", "/invite Aurora"),
            ("Slash whisper Ada, meet here!", "/whisper Ada meet here!"),
            ("Slash target. Training dummy.", "/target Training dummy"),
            ("slash My_Addon2, set Key=123", "/My_Addon2 set Key=123"),
            (
                "/w Ada-Realm Meet here, at 5!",
                "/w Ada-Realm Meet here, at 5!",
            ),
            ("/ dance.", "/dance"),
            ("Slash 2 Looking for a group!", "/2 Looking for a group!"),
            ("slash run print('Hi!')", "/run print('Hi!')"),
        ] {
            assert_eq!(normalize(words.into(), "en"), expected);
        }
    }

    #[test]
    fn localized_keywords_use_the_selected_language() {
        for (language, words, expected) in [
            ("de", "SCHRÄGSTRICH winken.", "/winken"),
            ("fr", "Barre oblique saluer.", "/saluer"),
            ("es", "Barra diagonal bailar.", "/bailar"),
            ("pt", "Barra oblíqua dançar.", "/dançar"),
            ("it", "Barra obliqua balla.", "/balla"),
            ("zh", "斜杠跳舞。", "/跳舞"),
            ("zh", "／揮手！", "/揮手"),
            ("ko", "슬래시 인사.", "/인사"),
            ("ru", "Слэш привет!", "/привет"),
            ("ru", "Slash танец.", "/танец"),
        ] {
            assert_eq!(normalize(words.into(), language), expected);
        }
    }

    #[test]
    fn ordinary_speech_and_incomplete_commands_are_unchanged() {
        for words in [
            "Wave.",
            "Please slash wave.",
            "Slash.",
            "Slashing damage!",
            "Slashwave",
            "Slash.com",
            "Sashwave.",
            "Sash wave.",
            "Barra diagonal bailar.",
            "Slash, ...",
            "Slash /",
            "//hello",
            "  A / B  ",
            "Meet at 1/2 past five.",
        ] {
            assert_eq!(normalize(words.into(), "en"), words);
        }
    }
}
