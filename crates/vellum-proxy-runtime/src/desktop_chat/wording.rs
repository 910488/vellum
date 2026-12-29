//! The few texts of the fallback's own that show up in a chat.

use axum::http::HeaderMap;

/// The languages Vellum speaks, for the few texts that show up in the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Japanese,
    SimplifiedChinese,
    TraditionalChinese,
}

impl Language {
    pub fn of(headers: &HeaderMap) -> Self {
        let tag = headers
            .get("oai-language")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match tag.as_str() {
            tag if tag.starts_with("ja") => Self::Japanese,
            tag if ["zh-tw", "zh-hk", "zh-mo", "zh-hant"]
                .iter()
                .any(|traditional| tag.starts_with(traditional)) =>
            {
                Self::TraditionalChinese
            }
            tag if tag.starts_with("zh") => Self::SimplifiedChinese,
            _ => Self::English,
        }
    }

    pub fn failed(self) -> &'static str {
        match self {
            Self::English => "Another account could not answer this time. Please try again.",
            Self::Japanese => {
                "別のアカウントから回答を取得できませんでした。もう一度お試しください。"
            }
            Self::SimplifiedChinese => "这次没能从其他账号取得回答，请再试一次。",
            Self::TraditionalChinese => "這次沒能從其他帳號取得回答，請再試一次。",
        }
    }

    pub fn no_image(self) -> &'static str {
        match self {
            Self::English => "The picture could not be read, so it was not sent to another account. Please try again.",
            Self::Japanese => "画像を読み込めなかったため、別のアカウントには送信していません。もう一度お試しください。",
            Self::SimplifiedChinese => "图片读取失败，没有发给其他账号。请再试一次。",
            Self::TraditionalChinese => "圖片讀取失敗，沒有送給其他帳號。請再試一次。",
        }
    }

    pub fn unsupported_file(self, name: &str) -> String {
        match self {
            Self::English => format!("Another account cannot read “{name}”. Send it again once this account has quota, or paste its text."),
            Self::Japanese => format!("別のアカウントでは「{name}」を読み取れません。このアカウントの利用枠が戻ってから送り直すか、本文を貼り付けてください。"),
            Self::SimplifiedChinese => format!("其他账号无法读取“{name}”。请等这个账号恢复额度后再发送，或直接粘贴文字内容。"),
            Self::TraditionalChinese => format!("其他帳號無法讀取「{name}」。請等這個帳號恢復額度後再送出，或直接貼上文字內容。"),
        }
    }
}
