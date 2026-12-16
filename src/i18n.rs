//! All user-visible UI strings (Ukrainian + English), switchable at runtime.
//! Each key lists both translations side by side so none can be forgotten.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::config::Corner;
use crate::detect::{Emotion, Gesture};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Uk,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Uk => "uk",
            Lang::En => "en",
        }
    }
    pub fn from_code(s: &str) -> Lang {
        if s.to_ascii_lowercase().starts_with("uk") {
            Lang::Uk
        } else {
            Lang::En
        }
    }
    /// System language: Ukrainian → УКР, anything else → EN.
    pub fn system() -> Lang {
        sys_locale::get_locale()
            .map(|l| Lang::from_code(&l))
            .unwrap_or(Lang::En)
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(if l == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Uk
    }
}

pub fn tr() -> &'static Strings {
    match lang() {
        Lang::Uk => &UK,
        Lang::En => &EN,
    }
}

macro_rules! strings {
    ($($key:ident : $uk:expr , $en:expr ;)*) => {
        pub struct Strings { $(pub $key: &'static str,)* }
        pub static UK: Strings = Strings { $($key: $uk,)* };
        pub static EN: Strings = Strings { $($key: $en,)* };
    };
}

strings! {
    // Title bar / main window
    to_mini: "Згорнути в міні-меню", "Collapse to mini menu";
    lang_title: "Мова / Language", "Мова / Language";
    detected: "Розпізнано", "Detected";
    mode_auto: "Авто", "Auto";
    mode_manual: "Ручний", "Manual";
    no_meme: "Без мема", "No meme";
    no_meme_lower: "без мема", "no meme";
    live: "В ефірі", "On air";
    hint_auto: "Мем підбирається за емоцією автоматично", "The meme is matched to your emotion automatically";
    hint_manual: "Оберіть емоцію чи мем — він одразу в ефірі", "Pick an emotion or meme — it goes on air instantly";
    tab_memes: "Меми", "Memes";
    tab_settings: "Камера і детектори", "Camera & detectors";
    now: "зараз", "now";
    on_air: "в ефірі", "on air";
    add_meme: "Додати мем", "Add meme";
    add_short: "Додати", "Add";
    upload: "Завантажити свій мем", "Upload your meme";
    upload_hint: "PNG, JPG, GIF, MP4 · або перетягніть у вікно", "PNG, JPG, GIF, MP4 · or drop into the window";
    emotions: "Емоції", "Emotions";
    gestures: "Жести", "Gestures";
    other: "Інше", "Other";
    memes_count: "мемів", "memes";
    drag: "Перетягнути", "Drag";
    open_app: "Відкрити MemeCam", "Open MemeCam";
    collapse: "Згорнути", "Collapse";
    expand: "Показати вибір емоцій", "Show emotion picker";
    thumb_edit: "Редагувати…", "Edit…";
    thumb_primary: "Зробити основним", "Make primary";
    thumb_test: "Тест у камері (3 с)", "Test on camera (3 s)";
    // Settings tab
    camera: "Камера", "Camera";
    camera_default: "Перша доступна", "First available";
    camera_file: "Файл (відео/фото)…", "File (video/photo)…";
    refresh: "Оновити список", "Refresh list";
    cam_starting: "Запуск камери…", "Starting camera…";
    cam_live: "Працює", "Running";
    cam_file: "Відтворення файлу", "Playing a file";
    cam_none: "Камеру не знайдено. Підключіть камеру або виберіть файл.", "No camera found. Connect one or pick a file.";
    cam_busy: "Камера зайнята іншою програмою. Закрийте її й натисніть «Повторити».", "The camera is used by another app. Close it and press Retry.";
    cam_disconnected: "Камеру відключено. Перепідключення кожні 2 с…", "Camera disconnected. Reconnecting every 2 s…";
    cam_error: "Помилка камери", "Camera error";
    retry: "Повторити", "Retry";
    vcam_mac: "Віртуальної камери на macOS немає (для неї потрібен підпис Apple Developer). Щоб показати MemeCam у Meet чи Zoom: в OBS додайте «Захоплення вікна» MemeCam, обріжте його до прев'ю й натисніть «Запустити віртуальну камеру», а в Meet виберіть камеру «OBS Virtual Camera».", "There is no virtual camera on macOS (it needs an Apple Developer signature). To show MemeCam in Meet or Zoom: in OBS add a Window Capture of MemeCam, crop it to the preview, click Start Virtual Camera, then pick \"OBS Virtual Camera\" as the camera in Meet.";
    vcam_ok: "Віртуальна камера MemeCam встановлена.", "MemeCam virtual camera is installed.";
    vcam_not_installed: "Віртуальна камера не встановлена.", "Virtual camera is not installed.";
    vcam_dll_missing: "Не знайдено memecam_cam.dll поруч із програмою.", "memecam_cam.dll is missing next to the app.";
    vcam_failed: "Не вдалося запустити віртуальну камеру.", "Could not start the virtual camera.";
    vcam_install: "Встановити", "Install";
    vcam_hint: "Після встановлення перезапустіть браузер і виберіть камеру MemeCam у налаштуваннях Meet.", "After installing, restart your browser and pick the MemeCam camera in Meet settings.";
    vcam_install_started: "Запущено встановлення камери (підтвердіть запит Windows).", "Camera installation started (confirm the Windows prompt).";
    detectors: "Детектори та відображення", "Detectors & display";
    t_emo: "Емоції", "Emotions";
    t_emo_sub: "Обличчя: радість, сум, злість…", "Face: joy, sadness, anger…";
    t_gest: "Жести", "Gestures";
    t_gest_sub: "Руки: палець вгору, долоня…", "Hands: thumbs up, palm…";
    t_show_emo: "Емоція на відео", "Emotion on video";
    t_show_emo_sub: "Назва і відсоток поверх прев'ю", "Name and confidence over the preview";
    t_frames: "Рамки на прев'ю", "Detection frames";
    t_frames_sub: "Показувати зону розпізнавання", "Show the detection area";
    det_off_hint: "Обидва вимкнені: моделі вивантажено з пам'яті.", "Both off: models are unloaded from memory.";
    det_loading_failed: "Модель не завантажилась, детектор вимкнено", "Model failed to load, detector disabled";
    sensitivity: "Чутливість", "Sensitivity";
    sens_hint: "Мем змінюється, лише коли впевненість вища за поріг — менше випадкових перемикань.", "The meme changes only when confidence is above the threshold — fewer accidental switches.";
    sec_look: "Вигляд мема", "Meme appearance";
    corner: "Кут", "Corner";
    size: "Розмір, % ширини", "Size, % of width";
    margin: "Відступ, %", "Margin, %";
    mirror: "Дзеркалити вихід", "Mirror output";
    mirror_hint: "Meet показує ВАШЕ прев'ю дзеркально, тож текст мема у вас виглядає навпаки, хоча співрозмовники бачать нормально.", "Meet mirrors YOUR self-view, so meme text looks reversed to you while others see it correctly.";
    fade: "Плавна поява/зникнення", "Fade in/out";
    video_frame: "Рамка (заокруглення й тінь)", "Frame (rounded corners & shadow)";
    show_neutral: "Показувати на нейтральне обличчя", "Show on a neutral face";
    sec_advanced: "Додатково", "Advanced";
    switch_margin: "Запас перемикання", "Switch margin";
    min_display: "Мін. час показу, мс", "Min. display time, ms";
    gesture_hold: "Утримання жесту, мс", "Gesture hold, ms";
    no_face_hold: "«Вийшов з кадру» через, мс", "“Left the frame” after, ms";
    rate: "Частота детекції, Гц", "Detection rate, Hz";
    smoothing: "Згладжування, кадрів", "Smoothing, frames";
    resolution: "Роздільність виходу", "Output resolution";
    output_fps_label: "FPS виходу", "Output FPS";
    analysis_width: "Ширина кадру для аналізу", "Analysis frame width";
    global_hotkeys: "Гарячі клавіші мемів (з Ctrl/Alt/Shift) працюють і поза вікном", "Meme hotkeys (with Ctrl/Alt/Shift) work outside the window too";
    lib_limits: "Ліміти бібліотеки", "Library limits";
    max_import: "Макс. розмір файлу, МБ", "Max file size, MB";
    clip_side: "Макс. сторона мема, px", "Max meme side, px";
    clip_fps: "Макс. FPS кліпа", "Max clip FPS";
    clip_seconds: "Макс. тривалість відео, с", "Max video length, s";
    rebuild_cache: "Перебудувати кеш мемів", "Rebuild meme cache";
    sec_library: "Бібліотека", "Library";
    manage_memes: "Розширений редактор мемів…", "Advanced meme editor…";
    restore_defaults: "Відновити стартовий набір", "Restore starter set";
    export_lib: "Експортувати бібліотеку…", "Export library…";
    import_lib: "Імпортувати бібліотеку…", "Import library…";
    open_data_dir: "Відкрити папку даних", "Open data folder";
    audio_hint: "Звук із відео ігнорується: віртуальна камера передає лише відео.", "Audio from videos is ignored: the virtual camera carries video only.";
    // Upload dialog
    new_meme: "Новий мем", "New meme";
    drop_title: "Перетягніть файл сюди", "Drop a file here";
    drop_or: "або", "or";
    choose_file: "оберіть файл", "choose a file";
    drop_formats: "PNG, JPG, GIF, WebP, MP4, MOV", "PNG, JPG, GIF, WebP, MP4, MOV";
    caption: "Підпис (необов'язково)", "Caption (optional)";
    caption_ph: "Напр. «ЩО?!»", "e.g. “WHAT?!”";
    target: "Показувати на емоцію або жест", "Show for emotion or gesture";
    target_manual: "Тільки вручну", "Manual only";
    cancel: "Скасувати", "Cancel";
    add: "Додати мем", "Add meme";
    // Advanced library editor
    back_to_preview: "⬅ До прев'ю", "⬅ Back to preview";
    drop_hint: "Перетягніть файли сюди (PNG, JPG, GIF, WebP, MP4, MOV…)", "Drop files here (PNG, JPG, GIF, WebP, MP4, MOV…)";
    search: "🔍 Пошук", "🔍 Search";
    filter_all: "Усі", "All";
    filter_emotion: "За емоцією", "By emotion";
    filter_gesture: "За жестом", "By gesture";
    filter_manual: "Тільки ручні", "Manual only";
    filter_disabled: "Вимкнені", "Disabled";
    filter_errors: "З помилками", "With errors";
    selected_n: "Вибрано", "Selected";
    bulk_enable: "Увімкнути", "Enable";
    bulk_disable: "Вимкнути", "Disable";
    bulk_delete: "Видалити", "Delete";
    bulk_add_trigger: "Додати тригер", "Add trigger";
    importing: "Імпорт", "Importing";
    import_failed: "Не вдалося імпортувати", "Import failed";
    import_done: "Додано", "Added";
    nothing_selected: "Виберіть мем зліва, щоб редагувати.", "Select a meme on the left to edit it.";
    empty_library: "Бібліотека порожня. Додайте мем кнопкою або перетягніть файли.", "The library is empty. Add a meme with the button or drop files.";
    ed_preview: "Прев'ю", "Preview";
    ed_test: "▶ Тест (3 с у камері)", "▶ Test (3 s on camera)";
    ed_name: "Назва", "Name";
    ed_enabled: "Увімкнено", "Enabled";
    ed_triggers: "Тригери", "Triggers";
    ed_add_trigger: "➕ Додати тригер", "➕ Add trigger";
    ed_manual_only: "Тригерів немає: тільки ручний вибір.", "No triggers: manual selection only.";
    trig_emotion: "Емоція", "Emotion";
    trig_gesture: "Жест", "Gesture";
    trig_combo: "Комбо", "Combo";
    trig_noface: "Людина вийшла з кадру", "Person left the frame";
    trig_active: "зараз виконується ✔", "active now ✔";
    trig_min_conf: "мін. впевненість", "min. confidence";
    ed_show: "Показ", "Playback";
    play_while: "Поки активно", "While active";
    play_once: "Один раз", "Once";
    play_fixed: "N секунд", "N seconds";
    play_loop: "Зациклити", "Loop";
    ed_priority: "Пріоритет", "Priority";
    ed_weight: "Вага", "Weight";
    ed_cooldown: "Кулдаун, с", "Cooldown, s";
    ed_hotkey: "Гаряча клавіша", "Hotkey";
    ed_hotkey_press: "Натисніть комбінацію…", "Press a key combination…";
    ed_hotkey_clear: "✖", "✖";
    ed_hotkey_conflict: "Ця комбінація вже використовується мемом", "This combination is already used by";
    ed_hotkey_reserved: "0–8, A і M без модифікаторів зарезервовані", "0–8, A and M without modifiers are reserved";
    ed_look: "Вигляд", "Appearance";
    ed_look_global: "Як у загальних налаштуваннях", "Same as global settings";
    ed_look_custom: "Свій кут / розмір / відступ", "Own corner / size / margin";
    ed_video: "Відео / анімація", "Video / animation";
    ed_trim_start: "Початок, с", "Start, s";
    ed_trim_end: "Кінець, с", "End, s";
    ed_speed: "Швидкість", "Speed";
    ed_chroma: "Хромакей (прибрати фон)", "Chroma key (remove background)";
    ed_chroma_pick: "Клікніть по картинці, щоб вибрати колір фону", "Click the picture to pick the background colour";
    ed_tolerance: "Толерантність", "Tolerance";
    ed_softness: "М'якість краю", "Edge softness";
    ed_apply: "Застосувати", "Apply";
    ed_rebuilding: "Перебудова кешу…", "Rebuilding cache…";
    ed_duplicate: "Дублювати", "Duplicate";
    ed_replace: "Замінити файл…", "Replace file…";
    ed_reveal: "Показати у файловій системі", "Show in file manager";
    ed_delete: "🗑 Видалити", "🗑 Delete";
    ed_delete_confirm: "Видалити мем", "Delete meme";
    yes_delete: "Так, видалити", "Yes, delete";
    broken: "⚠ Файл пошкоджений або відсутній", "⚠ File is damaged or missing";
    ed_info: "Інфо", "Info";
    // Library bundles
    bundle_merge_q: "Як імпортувати бібліотеку?", "How to import the library?";
    bundle_merge: "Злити з поточною (дублікати пропустити)", "Merge with the current one (skip duplicates)";
    bundle_replace: "Замінити поточну", "Replace the current one";
    exported: "Бібліотеку експортовано", "Library exported";
    bundle_skipped: "Пропущено дублікатів", "Duplicates skipped";
    defaults_restored: "Стартовий набір відновлюється…", "Restoring the starter set…";
    file_filter_media: "Меми", "Memes";
    file_filter_bundle: "Бібліотека MemeCam", "MemeCam library";
    // Tray
    tray_show: "Показати MemeCam", "Show MemeCam";
    tray_mini: "Міні-меню", "Mini menu";
    tray_quit: "Вийти", "Quit";
}

pub fn emotion_name(e: Emotion) -> &'static str {
    match (lang(), e) {
        (Lang::Uk, Emotion::Happy) => "Радість",
        (Lang::Uk, Emotion::Sad) => "Сум",
        (Lang::Uk, Emotion::Angry) => "Злість",
        (Lang::Uk, Emotion::Surprised) => "Здивування",
        (Lang::Uk, Emotion::Neutral) => "Нейтральне",
        (Lang::En, Emotion::Happy) => "Joy",
        (Lang::En, Emotion::Sad) => "Sadness",
        (Lang::En, Emotion::Angry) => "Anger",
        (Lang::En, Emotion::Surprised) => "Surprise",
        (Lang::En, Emotion::Neutral) => "Neutral",
    }
}

pub fn gesture_name(g: Gesture) -> &'static str {
    match (lang(), g) {
        (Lang::Uk, Gesture::ThumbsUp) => "Палець вгору",
        (Lang::Uk, Gesture::ThumbsDown) => "Палець вниз",
        (Lang::Uk, Gesture::OpenPalm) => "Долоня",
        (Lang::Uk, Gesture::Peace) => "Мир (V)",
        (Lang::Uk, Gesture::Fist) => "Кулак",
        (Lang::Uk, Gesture::Ok) => "OK",
        (Lang::Uk, Gesture::Heart) => "Серце",
        (Lang::Uk, Gesture::Scuba) => "Скуба",
        (Lang::Uk, Gesture::Pray) => "Молитва",
        (Lang::En, Gesture::ThumbsUp) => "Thumbs up",
        (Lang::En, Gesture::ThumbsDown) => "Thumbs down",
        (Lang::En, Gesture::OpenPalm) => "Open palm",
        (Lang::En, Gesture::Peace) => "Peace",
        (Lang::En, Gesture::Fist) => "Fist",
        (Lang::En, Gesture::Ok) => "OK",
        (Lang::En, Gesture::Heart) => "Heart",
        (Lang::En, Gesture::Scuba) => "Scuba cat",
        (Lang::En, Gesture::Pray) => "Pray",
    }
}

pub fn corner_name(c: Corner) -> &'static str {
    match (lang(), c) {
        (Lang::Uk, Corner::BottomRight) => "↘ Знизу справа",
        (Lang::Uk, Corner::BottomLeft) => "↙ Знизу зліва",
        (Lang::Uk, Corner::TopRight) => "↗ Зверху справа",
        (Lang::Uk, Corner::TopLeft) => "↖ Зверху зліва",
        (Lang::En, Corner::BottomRight) => "↘ Bottom right",
        (Lang::En, Corner::BottomLeft) => "↙ Bottom left",
        (Lang::En, Corner::TopRight) => "↗ Top right",
        (Lang::En, Corner::TopLeft) => "↖ Top left",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_language() {
        set_lang(Lang::En);
        assert_eq!(tr().mode_auto, "Auto");
        assert_eq!(emotion_name(Emotion::Happy), "Joy");
        set_lang(Lang::Uk);
        assert_eq!(tr().mode_auto, "Авто");
        assert_eq!(Lang::from_code("uk-UA"), Lang::Uk);
        assert_eq!(Lang::from_code("en_US"), Lang::En);
    }
}
