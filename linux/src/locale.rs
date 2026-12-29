#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLanguage {
    SimplifiedChinese,

    TraditionalChinese,

    Japanese,

    English,
}

pub fn language_from_tags(tags: &[String]) -> UiLanguage {
    for tag in tags {
        let normalized = tag.trim().to_ascii_lowercase().replace('_', "-");
        if normalized == "zh" || normalized.starts_with("zh-") {
            let traditional =
                normalized.contains("hant") || normalized.split('-').any(|part| matches!(part, "tw" | "hk" | "mo"));
            return if traditional {
                UiLanguage::TraditionalChinese
            } else {
                UiLanguage::SimplifiedChinese
            };
        }
        if normalized == "ja" || normalized.starts_with("ja-") {
            return UiLanguage::Japanese;
        }
        if normalized == "en" || normalized.starts_with("en-") {
            return UiLanguage::English;
        }
    }
    UiLanguage::English
}

fn usable_locale_tag(value: Option<String>) -> Option<String> {
    let text = value?;
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "C" || trimmed == "POSIX" || trimmed.starts_with("C.") {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn locale_tags(lc_all: Option<String>, lc_messages: Option<String>, lang: Option<String>) -> Vec<String> {
    [lc_all, lc_messages, lang]
        .into_iter()
        .filter_map(usable_locale_tag)
        .collect()
}

pub fn system_ui_language() -> UiLanguage {
    let tags = locale_tags(
        std::env::var("LC_ALL").ok(),
        std::env::var("LC_MESSAGES").ok(),
        std::env::var("LANG").ok(),
    );
    language_from_tags(&tags)
}

pub struct StartupPromptTexts {
    pub title: &'static str,
    pub message: &'static str,
    pub confirm: &'static str,
    pub cancel: &'static str,
    pub cancelled_error: &'static str,
    pub picker_title: &'static str,
    pub picker_prompt: &'static str,
    pub picker_message: &'static str,
    pub invalid_title: &'static str,
    pub invalid_message_prefix: &'static str,
    pub invalid_message_suffix: &'static str,
}

impl UiLanguage {
    pub fn startup_prompts(self) -> StartupPromptTexts {
        match self {
            Self::SimplifiedChinese => StartupPromptTexts {
                title: "需要选择游戏目录",
                message: "当前程序未附带游戏本体数据（game 目录），需要手动指定原版游戏文件夹才能运行。\n\n点击“继续”后，请在文件夹选择窗口中选择原版 Euphoria HD 的游戏目录（包含 pac 文件夹，或包含 game 目录的上级文件夹）。选择成功后会自动记住路径，下次启动无需重复选择。\n\n也可以通过 --data <目录> 参数指定游戏目录。",
                confirm: "继续",
                cancel: "取消",
                cancelled_error: "未选择游戏目录，程序退出。可通过 --data <目录> 指定游戏目录，或将游戏数据放入 ",
                picker_title: "选择 Euphoria 游戏目录",
                picker_prompt: "选择",
                picker_message: "请选择包含 pac 文件夹（内含 .ypf 文件）的原版游戏目录，或直接选择 game / pac 文件夹。",
                invalid_title: "未找到游戏数据",
                invalid_message_prefix: "所选文件夹（",
                invalid_message_suffix: "）内未找到 pac/*.ypf 或 ysbin 等游戏数据。\n\n请重新选择原版游戏文件夹，或点击“取消”退出程序。",
            },
            Self::TraditionalChinese => StartupPromptTexts {
                title: "需要選擇遊戲目錄",
                message: "此程式未包含遊戲本體資料（game 目錄），需要手動指定原版遊戲資料夾才能執行。\n\n按一下「繼續」後，請在資料夾選擇視窗中選擇原版 Euphoria HD 的遊戲資料夾（包含 pac 資料夾，或包含 game 目錄的上層資料夾）。選擇成功後會自動記住路徑，下次啟動無需重複選擇。\n\n也可以透過 --data <目錄> 參數指定遊戲目錄。",
                confirm: "繼續",
                cancel: "取消",
                cancelled_error: "未選擇遊戲目錄，程式結束。可透過 --data <目錄> 指定遊戲目錄，或將遊戲資料放入 ",
                picker_title: "選擇 Euphoria 遊戲目錄",
                picker_prompt: "選擇",
                picker_message: "請選擇包含 pac 資料夾（內含 .ypf 檔案）的原版遊戲目錄，或直接選擇 game / pac 資料夾。",
                invalid_title: "未找到遊戲資料",
                invalid_message_prefix: "所選資料夾（",
                invalid_message_suffix: "）內未找到 pac/*.ypf 或 ysbin 等遊戲資料。\n\n請重新選擇原版遊戲資料夾，或按一下「取消」結束程式。",
            },
            Self::Japanese => StartupPromptTexts {
                title: "ゲームフォルダの選択",
                message: "このアプリにはゲーム本体のデータ（game フォルダ）が含まれていません。起動するには、オリジナルのゲームフォルダを手動で選択する必要があります。\n\n「続ける」をクリック後、フォルダ選択画面でオリジナルの Euphoria HD フォルダ（pac フォルダを含むフォルダ、または game フォルダを含む親フォルダ）を選択してください。選択したパスは自動的に保存され、次回起動時から自動的に使用されます。\n\n--data <フォルダ> オプションで直接指定することもできます。",
                confirm: "続ける",
                cancel: "キャンセル",
                cancelled_error: "ゲームフォルダが選択されなかったため終了します。--data <フォルダ> で指定するか、ゲームデータを次の場所に配置してください: ",
                picker_title: "Euphoria のゲームフォルダを選択",
                picker_prompt: "選択",
                picker_message: "pac フォルダ（.ypf ファイルを含む）があるオリジナルゲームフォルダ、または game / pac フォルダを選択してください。",
                invalid_title: "ゲームデータが見つかりません",
                invalid_message_prefix: "選択したフォルダ（",
                invalid_message_suffix: "）には pac/*.ypf または ysbin などのゲームデータがありません。\n\n別のゲームフォルダを選択するか、「キャンセル」で終了してください。",
            },
            Self::English => StartupPromptTexts {
                title: "Select Game Folder",
                message: "This build does not include the game data (game folder). You need to select your original Euphoria HD game folder to play.\n\nClick \"Continue\" and choose the original game folder containing pac/ (or a parent folder containing game/, or the pac folder itself) in the folder picker. Your selection is saved and used automatically on future launches.\n\nYou can also pass --data <dir> to specify the folder.",
                confirm: "Continue",
                cancel: "Cancel",
                cancelled_error: "No game folder was selected. Pass --data <dir> or place the game data in ",
                picker_title: "Select Euphoria Game Folder",
                picker_prompt: "Choose",
                picker_message: "Choose the original game folder containing pac/ (with .ypf files), or the game or pac folder directly.",
                invalid_title: "Game Data Not Found",
                invalid_message_prefix: "The selected folder (",
                invalid_message_suffix: ") does not contain pac/*.ypf or game data folders such as ysbin.\n\nChoose another game folder, or click Cancel to quit.",
            },
        }
    }
}
