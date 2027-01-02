//! Lightweight zero-dependency localization (i18n) for ExileOracle:
//! Español (es), English (en), Português (pt), Français (fr), Русский (ru), 日本語 (ja), 中文 (zh).

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Es = 0,
    En = 1,
    Pt = 2,
    Fr = 3,
    Ru = 4,
    Ja = 5,
    Zh = 6,
}

impl Lang {
    pub fn from_code(code: &str) -> Self {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" | "english" | "inglés" | "ingles" => Self::En,
            "pt" | "pt-br" | "portugues" | "português" | "portuguese" => Self::Pt,
            "fr" | "french" | "francais" | "français" | "frances" | "francés" => Self::Fr,
            "ru" | "russian" | "ruso" => Self::Ru,
            "ja" | "jp" | "japanese" | "japones" | "japonés" => Self::Ja,
            "zh" | "cn" | "zh-cn" | "chinese" | "chino" => Self::Zh,
            _ => Self::Es,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Es => "es",
            Self::En => "en",
            Self::Pt => "pt",
            Self::Fr => "fr",
            Self::Ru => "ru",
            Self::Ja => "ja",
            Self::Zh => "zh",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Es => "Español",
            Self::En => "English",
            Self::Pt => "Português",
            Self::Fr => "Français",
            Self::Ru => "Русский",
            Self::Ja => "日本語",
            Self::Zh => "中文",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Es => Self::En,
            Self::En => Self::Pt,
            Self::Pt => Self::Fr,
            Self::Fr => Self::Ru,
            Self::Ru => Self::Ja,
            Self::Ja => Self::Zh,
            Self::Zh => Self::Es,
        }
    }
}

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_language(lang: Lang) {
    ACTIVE_LANG.store(lang as u8, Ordering::Relaxed);
}

pub fn set_language_by_code(code: &str) {
    set_language(Lang::from_code(code));
}

pub fn active_lang() -> Lang {
    match ACTIVE_LANG.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Pt,
        3 => Lang::Fr,
        4 => Lang::Ru,
        5 => Lang::Ja,
        6 => Lang::Zh,
        _ => Lang::Es,
    }
}

/// Translates static UI strings from the canonical Spanish source string.
pub fn tr(es: &'static str) -> &'static str {
    let lang = active_lang();
    if lang == Lang::Es {
        return es;
    }
    let idx = (lang as usize) - 1; // 0=En, 1=Pt, 2=Fr, 3=Ru, 4=Ja, 5=Zh
    let row: Option<[&'static str; 6]> = match es {
        // Navigation & page titles
        "Inicio" => Some(["Home", "Início", "Accueil", "Главная", "ホーム", "首页"]),
        "Alijo" => Some(["Stash", "Baú", "Coffre", "Тайник", "スタッシュ", "仓库"]),
        "Runas" => Some(["Runes", "Runas", "Runes", "Руны", "ルーン", "符文"]),
        "Templo" => Some(["Temple", "Templo", "Temple", "Храм", "神殿", "神庙"]),
        "Rumores" => Some(["Rumours", "Rumores", "Rumeurs", "Слухи", "噂", "传闻"]),
        "Ritual" => Some(["Ritual", "Ritual", "Rituel", "Ритуал", "リチュアル", "仪式"]),
        "Ajustes" => Some(["Settings", "Ajustes", "Paramètres", "Настройки", "設定", "设置"]),
        "Resumen general" => Some(["Overview", "Visão geral", "Vue d'ensemble", "Обзор", "概要", "概览"]),
        "Rastreador del alijo" => Some(["Stash Tracker", "Rastreador do Baú", "Suivi du coffre", "Трекер тайника", "スタッシュ追跡", "仓库估值"]),
        "Expedition · Runeshape" => Some(["Expedition · Runeshape", "Expedition · Runeshape", "Expédition · Runes", "Экспедиция · Руны", "エクスペディション", "远征 · 符文"]),
        "Templo Vaal · Atziri" => Some(["Vaal Temple · Atziri", "Templo Vaal · Atziri", "Temple Vaal · Atziri", "Храм Ваал · Атзири", "ヴァール神殿", "瓦尔神庙 · 阿兹里"]),
        "Rumores Expedition 1.0" => Some(["Expedition Rumours 1.0", "Rumores Expedition 1.0", "Rumeurs Expédition 1.0", "Слухи Экспедиции 1.0", "遠征の噂 1.0", "远征传闻 1.0"]),
        "Ritual · Omens" => Some(["Ritual · Omens", "Ritual · Omens", "Rituel · Présages", "Ритуал · Знамения", "リチュアル · オーメン", "仪式 · 预兆"]),
        "Último escaneo · Ritual Favours (Omens)" => Some([
            "Last scan · Ritual Favours (Omens)",
            "Último scan · Ritual Favours (Omens)",
            "Dernier scan · Ritual Favours (Présages)",
            "Последний скан · Ритуал (Знамения)",
            "最新スキャン · リチュアル (オーメン)",
            "最近扫描 · 仪式供品 (预兆)",
        ]),
        "Abre Favours en Ritual (PoE 2) y pulsa F7 para valorar los Omens." => Some([
            "Open Ritual Favours in PoE 2 and press F7 to price all Omens.",
            "Abra Favours no Ritual (PoE 2) e pressione F7 para avaliar os Omens.",
            "Ouvrez Favours en Rituel (PoE 2) et appuyez sur F7.",
            "Откройте Favours в Ритуале (PoE 2) и нажмите F7.",
            "PoE 2でリチュアルのFavoursを開きF7を押してください。",
            "在 PoE 2 中打开仪式供品窗口并按 F7 估值所有预兆。",
        ]),
        "Ajustes y atajos" => Some(["Settings & Hotkeys", "Ajustes e Atalhos", "Paramètres & Raccourcis", "Настройки и клавиши", "設定とホットキー", "设置与快捷键"]),

        // Primary buttons & actions
        "Valorar Todo" => Some(["Value All", "Avaliar Tudo", "Tout évaluer", "Оценить всё", "一括査定", "全部估值"]),
        "Reset" => Some(["Reset", "Resetar", "Réinit.", "Сброс", "リセット", "重置"]),
        "Esto borrará todo el progreso" => Some([
            "This will erase all progress",
            "Isso apagará todo o progresso",
            "Cela effacera toute la progression",
            "Это удалит весь прогресс",
            "すべての進捗が削除されます",
            "这将清除所有进度",
        ]),
        "Borrar todo" => Some([
            "Delete all",
            "Apagar tudo",
            "Tout effacer",
            "Удалить всё",
            "すべて削除",
            "全部删除",
        ]),
        "Cancelar" => Some(["Cancel", "Cancelar", "Annuler", "Отмена", "キャンセル", "取消"]),
        "Buscar objetos..." => Some(["Search items...", "Buscar itens...", "Rechercher...", "Поиск предметов...", "アイテム検索...", "搜索物品..."]),
        "Buscar objetos…" => Some(["Search items…", "Buscar itens…", "Rechercher…", "Поиск предметов…", "アイテム検索…", "搜索物品…"]),
        "Balance diario y caché reiniciados" => Some([
            "Daily balance and cache reset",
            "Saldo diário e cache resetados",
            "Bilan du jour et cache réinitialisés",
            "Дневной баланс и кэш сброшены",
            "本日の残高とキャッシュをリセットしました",
            "今日资产与缓存已重置",
        ]),
        " · parcial" => Some([" · partial", " · parcial", " · partiel", " · частично", " · 一部", " · 部分"]),
        "Restaurar" => Some(["Reset", "Restaurar", "Réinit.", "Сброс", "リセット", "恢复默认"]),
        "Cambiar" => Some(["Change", "Alterar", "Modifier", "Изменить", "変更", "更改"]),
        "Pulsa tecla..." => Some(["Press key...", "Pressione...", "Appuyez...", "Нажмите...", "キー入力...", "请按键..."]),

        // Dashboard & Stash cards
        "Balance total del día" => Some(["Daily Total Balance", "Saldo Total do Dia", "Bilan total du jour", "Баланс за день", "本日の合計残高", "今日总资产"]),
        "Desglose de valor" => Some(["Value Breakdown", "Detalhamento", "Répartition", "Структура стоимости", "資産内訳", "资产分布"]),
        "Por categoría en la última lectura" => Some(["By category in latest scan", "Por categoria na última leitura", "Par catégorie (dernier scan)", "По категориям (последнее)", "最新スキャンのカテゴリ別", "按最近一次扫描分类"]),
        "Sin datos aún" => Some(["No data yet", "Sem dados ainda", "Aucune donnée", "Нет данных", "データなし", "暂无数据"]),
        "Detalles de la instantánea" => Some(["Snapshot Details", "Detalhes da Leitura", "Détails du scan", "Детали снимка", "スナップショット詳細", "快照详情"]),
        "Objeto" => Some(["Item", "Item", "Objet", "Предмет", "アイテム", "物品"]),
        "Cant." => Some(["Qty", "Qtd.", "Qté", "Кол.", "数量", "数量"]),
        "Valor" => Some(["Value", "Valor", "Valeur", "Цена", "価値", "价值"]),
        "Todas" => Some(["All", "Todas", "Tout", "Все", "すべて", "全部"]),
        "Divisas" => Some(["Currency", "Moedas", "Monnaies", "Валюта", "カレンシー", "通货"]),
        "Esencias" => Some(["Essences", "Essências", "Essences", "Сущности", "エッセンス", "精华"]),
        "Fragmentos" => Some(["Fragments", "Fragmentos", "Fragments", "Фрагменты", "フラグメント", "碎片"]),
        "Gemas" => Some(["Gems", "Gemas", "Gemmes", "Камни", "ジェム", "技能宝石"]),
        "Otros" => Some(["Other", "Outros", "Autres", "Прочее", "その他", "其他"]),
        "Último escaneo · Runeshape Combinations" => Some(["Latest Scan · Runeshape Combinations", "Última Leitura · Runeshape", "Dernier scan · Runeshape", "Последнее сканирование · Руны", "最新スキャン · ルーン", "最近扫描 · 符文组合"]),
        "Abre Runeshape Combinations en PoE 2 y pulsa F7." => Some(["Open Runeshape Combinations in PoE 2 and press F7.", "Abra Runeshape Combinations no PoE 2 e aperte F7.", "Ouvrez Runeshape Combinations dans PoE 2 et appuyez sur F7.", "Откройте Runeshape Combinations в PoE 2 и нажмите F7.", "PoE 2でRuneshapeを開いてF7を押してください。", "在 PoE 2 中打开符文组合界面并按 F7。"]),
        "Guía de Rumores Expedition (1.0)" => Some(["Expedition Rumours Guide (1.0)", "Guia de Rumores Expedition (1.0)", "Guide des rumeurs Expédition (1.0)", "Гайд по слухам Экспедиции (1.0)", "遠征の噂ガイド (1.0)", "远征传闻指南 (1.0)"]),
        "Balance del día" => Some(["Daily Balance", "Saldo do Dia", "Bilan du jour", "Баланс за день", "本日の残高", "今日余额"]),
        "Catálogo poe.ninja" => Some(["poe.ninja Catalog", "Catálogo poe.ninja", "Catalogue poe.ninja", "Каталог poe.ninja", "poe.ninja カタログ", "poe.ninja 目录"]),
        "Runeshape OCR" => Some(["Runeshape OCR", "Runeshape OCR", "Runeshape OCR", "Runeshape OCR", "Runeshape OCR", "Runeshape OCR"]),
        "Actividad reciente" => Some(["Recent Activity", "Atividade Recente", "Activité récente", "Недавняя активность", "最近のアクティビティ", "近期活动"]),
        "Origen" => Some(["Source", "Origem", "Source", "Источник", "取得元", "来源"]),
        "Unitario" => Some(["Unit", "Unitário", "Unitaire", "За шт.", "単価", "单价"]),
        "Valor total ▲" => Some(["Total Value ▲", "Valor total ▲", "Valeur totale ▲", "Общая цена ▲", "合計価値 ▲", "总价值 ▲"]),
        "Valor total ▼" => Some(["Total Value ▼", "Valor total ▼", "Valeur totale ▼", "Общая цена ▼", "合計価値 ▼", "总价值 ▼"]),
        "Pulsa Valorar alijo (F7) para tu pestaña actual o Valorar todo (públicas) para un balance global." => Some([
            "Press Value Stash (F7) for your current tab or Value All (public) for a global balance.",
            "Pressione Avaliar baú (F7) na aba atual ou Avaliar Tudo (públicas) para saldo global.",
            "Appuyez sur Évaluer coffre (F7) pour l'onglet actuel ou Tout évaluer pour le bilan global.",
            "Нажмите Оценить тайник (F7) для текущей вкладки или Оценить всё для общего баланса.",
            "現在のタブで「スタッシュ査定(F7)」または全体集計で「一括査定」を押してください。",
            "点击“估值仓库 (F7)”扫描当前页，或点击“全部估值”统计公开仓库总资产。",
        ]),
        "Ningún objeto coincide con el filtro actual." => Some([
            "No items match the current filter.",
            "Nenhum item corresponde ao filtro atual.",
            "Aucun objet ne correspond au filtre actuel.",
            "Нет предметов, соответствующих фильтру.",
            "現在のフィルターに一致するアイテムはありません。",
            "没有符合当前筛选条件的物品。",
        ]),
        "Guía del Templo Vaal (Alva / Atziri / Sinergias)" => Some([
            "Vaal Temple Guide (Alva / Atziri / Synergies)",
            "Guia do Templo Vaal (Alva / Atziri / Sinergias)",
            "Guide du Temple Vaal (Alva / Atziri / Synergies)",
            "Гайд по храму Ваал (Альва / Атзири / Синергии)",
            "ヴァール神殿ガイド (アルバ / アツィリ / シナジー)",
            "瓦尔神庙指南 (阿尔瓦 / 阿兹里 / 协同)",
        ]),
        "Rumores Expedition 1.0 (mejor a peor)" => Some([
            "Expedition Rumours 1.0 (best to worst)",
            "Rumores Expedition 1.0 (melhor para pior)",
            "Rumeurs Expédition 1.0 (du meilleur au pire)",
            "Слухи Экспедиции 1.0 (от лучших к худшим)",
            "遠征の噂 1.0 (おすすめ順)",
            "远征传闻 1.0 (从优到劣)",
        ]),

        // Settings
        "Atajos de teclado o mando (Ctrl+D siempre activo en cualquier pestaña)" => Some([
            "Keyboard or controller hotkeys (Ctrl+D always active in any tab)",
            "Atalhos de teclado ou controle (Ctrl+D sempre ativo em qualquer aba)",
            "Raccourcis clavier ou manette (Ctrl+D toujours actif)",
            "Горячие клавиши (Ctrl+D работает всегда на любой вкладке)",
            "キーボード/コントローラー設定 (Ctrl+D は常に有効)",
            "键盘或手柄快捷键 (Ctrl+D 在任意标签页始终生效)",
        ]),
        "Escanear / valorar (modo activo)" => Some([
            "Scan / price-check (active tab)",
            "Escanear / avaliar (modo ativo)",
            "Scanner / évaluer (onglet actif)",
            "Сканировать / оценить (активная вкладка)",
            "スキャン / 査定 (現在のタブ)",
            "扫描 / 估值 (当前模式)",
        ]),
        "Actualizar precios (poe.ninja)" => Some([
            "Update prices (poe.ninja)",
            "Atualizar preços (poe.ninja)",
            "Mettre à jour les prix (poe.ninja)",
            "Обновить цены (poe.ninja)",
            "価格データを更新 (poe.ninja)",
            "更新价格数据 (poe.ninja)",
        ]),
        "Buscar actualización (GitHub)" => Some([
            "Check for updates (GitHub)",
            "Verificar atualizações (GitHub)",
            "Vérifier les mises à jour (GitHub)",
            "Проверить обновления (GitHub)",
            "アップデート確認 (GitHub)",
            "检查更新 (GitHub)",
        ]),
        "Price Check de objeto (global)" => Some([
            "Item Price Check (global)",
            "Price Check de item (global)",
            "Estimation d'objet (global)",
            "Оценка предмета (глобальная)",
            "アイテム価格査定 (グローバル)",
            "物品查价 (全局热键)",
        ]),
        "Ir al Hideout (/hideout)" => Some([
            "Go to Hideout (/hideout)",
            "Ir para Hideout (/hideout)",
            "Aller au Repaire (/hideout)",
            "В убежище (/hideout)",
            "隠れ家へ移動 (/hideout)",
            "前往藏身处 (/hideout)",
        ]),
        "Pulsa tecla… (Esc)" => Some(["Press key… (Esc)", "Pressione… (Esc)", "Touche… (Échap)", "Нажмите… (Esc)", "キー入力… (Esc)", "请按键… (Esc)"]),
        "Cambiar tecla" => Some(["Change key", "Alterar tecla", "Changer", "Сменить клавишу", "キー変更", "更改按键"]),
        "Reset teclas" => Some(["Reset keys", "Resetar teclas", "Réinitialiser", "Сброс клавиш", "キー初期化", "重置快捷键"]),
        "Cuenta y pestañas excluidas (Trade 2)" => Some([
            "Account & excluded tabs (Trade 2)",
            "Conta e abas excluídas (Trade 2)",
            "Compte et onglets exclus (Trade 2)",
            "Аккаунт и исключённые вкладки (Trade 2)",
            "アカウントと除外タブ (Trade 2)",
            "账号与排除仓库页 (Trade 2)",
        ]),
        "Actualizar" => Some(["Updates", "Atualizar", "Mises à jour", "Обновление", "アップデート", "更新"]),
        "Cuenta PoE 2" => Some(["PoE 2 Account", "Conta PoE 2", "Compte PoE 2", "Аккаунт PoE 2", "PoE 2 アカウント", "PoE 2 账号"]),
        "POESESSID (Trade 2)" => Some(["POESESSID (Trade 2)", "POESESSID (Trade 2)", "POESESSID (Trade 2)", "POESESSID (Trade 2)", "POESESSID (Trade 2)", "POESESSID (Trade 2)"]),
        "Pega tu cookie POESESSID (Ctrl+V)" => Some([
            "Paste your POESESSID cookie (Ctrl+V)",
            "Cole seu cookie POESESSID (Ctrl+V)",
            "Collez votre cookie POESESSID (Ctrl+V)",
            "Вставьте cookie POESESSID (Ctrl+V)",
            "POESESSID Cookieを貼り付け (Ctrl+V)",
            "粘贴你的 POESESSID Cookie (Ctrl+V)",
        ]),
        "Abrir PoE Trade ↗" => Some([
            "Open PoE Trade ↗",
            "Abrir PoE Trade ↗",
            "Ouvrir PoE Trade ↗",
            "Открыть PoE Trade ↗",
            "PoE Trade を開く ↗",
            "打开 PoE Trade ↗",
        ]),
        "Ej: TuCuenta#1234" => Some(["e.g. YourAccount#1234", "Ex: SuaConta#1234", "Ex : VotreCompte#1234", "Напр.: YourAcc#1234", "例: YourAccount#1234", "例: YourAccount#1234"]),
        "Ej: uniques, únicos, 4" => Some(["e.g. uniques, unique, 4", "Ex: uniques, únicos, 4", "Ex : uniques, unique, 4", "Напр.: uniques, уники, 4", "例: uniques, unique, 4", "例: uniques, 暗金, 4"]),
        "Confianza" => Some(["Confidence", "Confiança", "Confiance", "Уверенность", "信頼度", "置信度"]),
        "Atajos globales" => Some(["Global Hotkeys", "Atalhos Globais", "Raccourcis globaux", "Горячие клавиши", "グローバルホットキー", "全局快捷键"]),
        "Cuenta, exclusiones y actualización" => Some(["Account, Exclusions & Updates", "Conta, Exclusões e Atualização", "Compte, exclusions & MAJ", "Аккаунт, фильтры и обновления", "アカウント・除外・更新", "账号、排除与更新"]),
        "Cuenta PoE" => Some(["PoE Account", "Conta PoE", "Compte PoE", "Аккаунт PoE", "PoEアカウント", "PoE 账号"]),
        "Excluir en Valorar todo" => Some(["Exclude in Value All", "Excluir de Avaliar Tudo", "Exclure de Tout évaluer", "Исключить из оценки", "一括査定から除外", "全部估值排除"]),
        "Separa por coma las pestañas que 'Valorar todo' ignorará (por defecto: únicos). Se guarda en config.json." => Some([
            "Comma-separated tabs ignored by 'Value All' (default: uniques). Saved in config.json.",
            "Separe por vírgula as abas ignoradas em 'Avaliar Tudo' (padrão: únicos). Salvo em config.json.",
            "Onglets séparés par des virgules ignorés par 'Tout évaluer' (défaut : uniques). Sauvé dans config.json.",
            "Вкладки через запятую, игнорируемые при оценке (по умолч.: уники). Сохраняется в config.json.",
            "一括査定で除外するタブをカンマ区切りで指定（既定: ユニーク）。config.jsonに保存。",
            "用逗号分隔全部估值时忽略的仓库页（默认：暗金）。保存在 config.json。",
        ]),
        "Tema visual, divisas y tipografía" => Some(["Theme, Currency & Typography", "Tema, Moedas e Tipografia", "Thème, monnaies & police", "Тема, валюта и шрифт", "テーマ・通貨・フォント", "主题、通货与字体"]),
        "Divisas ▾" => Some(["Currency ▾", "Moedas ▾", "Monnaies ▾", "Валюта ▾", "通貨表記 ▾", "通货格式 ▾"]),
        "Idioma ▾" => Some(["Language ▾", "Idioma ▾", "Langue ▾", "Язык ▾", "言語 ▾", "语言 ▾"]),
        "Fuente" => Some(["Font", "Fonte", "Police", "Шрифт", "フォント", "字体"]),
        "Estilo" => Some(["Style", "Estilo", "Style", "Стиль", "スタイル", "样式"]),
        "Negrita: ON" => Some(["Bold: ON", "Negrito: ON", "Gras : ON", "Жирный: ВКЛ", "太字: ON", "粗体: 开"]),
        "Negrita: OFF" => Some(["Bold: OFF", "Negrito: OFF", "Gras : OFF", "Жирный: ВЫКЛ", "太字: OFF", "粗体: 关"]),
        "PoE 2 en Ventana sin bordes" => Some(["PoE 2 in Windowed Fullscreen", "PoE 2 em Janela sem bordas", "PoE 2 en fenêtré sans bordure", "PoE 2 в окне без рамки", "PoE 2 ボーダレスウィンドウ", "PoE 2 无边框窗口模式"]),
        "Ctrl+Shift+Q salir  |  ExileOracle" => Some(["Ctrl+Shift+Q quit  |  ExileOracle", "Ctrl+Shift+Q sair  |  ExileOracle", "Ctrl+Shift+Q quitter  |  ExileOracle", "Ctrl+Shift+Q выход  |  ExileOracle", "Ctrl+Shift+Q 終了  |  ExileOracle", "Ctrl+Shift+Q 退出  |  ExileOracle"]),

        // Price Check Popup
        "Base exacta" => Some(["Exact Base", "Base Exata", "Base exacte", "Точная база", "ベース一致", "精确底材"]),
        "Sin identificar" => Some(["Unidentified", "Não identificado", "Non identifié", "Не опознано", "未鑑定", "未鉴定"]),
        "Identificado" => Some(["Identified", "Identificado", "Identifié", "Опознано", "鑑定済み", "已鉴定"]),
        "Id.: Cualq." => Some(["Id.: Any", "Id.: Qualq.", "Id. : Tout", "Опозн.: Любое", "鑑定: 指定なし", "鉴定: 任意"]),
        "Corrupto: Cualq." => Some(["Corrupt: Any", "Corromp.: Qualq.", "Corrompu : Tout", "Оскв.: Любое", "コラプト: 不問", "腐化: 任意"]),
        "Corrupto: Sí" => Some(["Corrupt: Yes", "Corromp.: Sim", "Corrompu : Oui", "Оскв.: Да", "コラプト: あり", "腐化: 是"]),
        "Corrupto: No" => Some(["Corrupt: No", "Corromp.: Não", "Corrompu : Non", "Оскв.: Нет", "コラプト: なし", "腐化: 否"]),
        "Rareza: Cualq." => Some(["Rarity: Any", "Raridade: Qualq.", "Rareté : Tout", "Редкость: Любая", "レア度: 不問", "稀有度: 任意"]),
        "Rareza: Normal" => Some(["Rarity: Normal", "Raridade: Normal", "Rareté : Normal", "Редкость: Обычн.", "レア度: ノーマル", "稀有度: 普通"]),
        "Rareza: Mágico" => Some(["Rarity: Magic", "Raridade: Mágico", "Rareté : Magique", "Редкость: Магич.", "レア度: マジック", "稀有度: 魔法"]),
        "Rareza: Raro" => Some(["Rarity: Rare", "Raridade: Raro", "Rareté : Rare", "Редкость: Редкий", "レア度: レア", "稀有度: 稀有"]),
        "Pref. libres" => Some(["Open Pref.", "Pref. livres", "Préf. libres", "Своб. преф.", "空きP", "空前缀"]),
        "Suf. libres" => Some(["Open Suff.", "Suf. livres", "Suff. libres", "Своб. суфф.", "空きS", "空后缀"]),
        "◆ Precio rápido" => Some(["◆ Quick Price", "◆ Preço Rápido", "◆ Prix rapide", "◆ Быстрая цена", "◆ クイック価格", "◆ 快速估价"]),
        "◆ Coincidencia exacta" => Some(["◆ Exact Match", "◆ Exato", "◆ Exact", "◆ Точное совп.", "◆ 完全一致", "◆ 精确匹配"]),
        "◆ Amplio (-10%)" => Some(["◆ Broad (-10%)", "◆ Amplo (-10%)", "◆ Large (-10%)", "◆ Широкий (-10%)", "◆ 広め (-10%)", "◆ 宽泛 (-10%)"]),
        "PRECIO RECOMENDADO DE VENTA" => Some(["RECOMMENDED SALE PRICE", "PREÇO RECOMENDADO DE VENDA", "PRIX DE VENTE RECOMMANDÉ", "РЕКОМЕНДУЕМАЯ ЦЕНА", "推奨販売価格", "推荐售价"]),
        "Buscar" => Some(["Search", "Buscar", "Chercher", "Поиск", "検索", "搜索"]),
        "Copiar precio" => Some(["Copy price", "Copiar preço", "Copier prix", "Копировать", "価格コピー", "复制价格"]),
        "¡Copiado!" => Some(["Copied!", "Copiado!", "Copié !", "Скопировано!", "コピー完了!", "已复制!"]),
        "Pulsa Buscar para calcular el precio recomendado" => Some([
            "Click Search to calculate recommended price",
            "Clique em Buscar para calcular o preço",
            "Cliquez sur Chercher pour estimer le prix",
            "Нажмите Поиск для расчёта цены",
            "「検索」を押して推奨価格を計算",
            "点击搜索计算推荐价格",
        ]),
        "Sin suficientes anuncios para estimar" => Some([
            "Not enough listings to estimate",
            "Sem anúncios suficientes para estimar",
            "Pas assez d'annonces pour estimer",
            "Недостаточно лотов для оценки",
            "見積もりに十分な出品がありません",
            "挂单数量不足，无法估算",
        ]),
        "Sin afijos filtrables (búsqueda directa por nombre/tipo)" => Some([
            "No filterable mods (direct name/type search)",
            "Sem afixos filtráveis (busca direta por nome/tipo)",
            "Aucun affixe filtrable (recherche par nom/type)",
            "Нет фильтруемых модов (поиск по имени/базе)",
            "絞り込み可能なModなし（名前/ベース検索）",
            "无可选词缀（按名称/底材直接搜索）",
        ]),
        "Precio" => Some(["Price", "Preço", "Prix", "Цена", "価格", "价格"]),
        "Equiv." => Some(["Equiv.", "Equiv.", "Équiv.", "Эквив.", "換算", "折合"]),
        "Listado" => Some(["Listed", "Listado", "Publié", "Выставлен", "出品", "上架时间"]),
        "VENTA DIRECTA ANGE" => Some(["ANGE DIRECT EXCHANGE", "VENDA DIRETA ANGE", "ÉCHANGE DIRECT ANGE", "ПРЯМОЙ ОБМЕН ANGE", "ANGE 直接取引", "ANGE 通货直售"]),
        "VENTA DIRECTA ANGE · poe.ninja" => Some(["ANGE DIRECT · poe.ninja", "VENDA ANGE · poe.ninja", "ÉCHANGE ANGE · poe.ninja", "ОБМЕН ANGE · poe.ninja", "ANGE直売 · poe.ninja", "ANGE直售 · poe.ninja"]),
        "Sin anuncios con estos filtros. Prueba Amplio (-10%) o desmarca un afijo." => Some([
            "No listings match these filters. Try Broad (-10%) or uncheck a mod.",
            "Sem anúncios com estes filtros. Tente Amplo (-10%) ou desmarque um afixo.",
            "Aucune annonce avec ces filtres. Essayez Large (-10%) ou décochez un mod.",
            "Лоты не найдены. Попробуйте Широкий (-10%) или снимите фильтр.",
            "条件に一致する出品がありません。広め(-10%)やMod解除をお試しください。",
            "无符合条件的挂单，请尝试宽泛(-10%)或取消部分词缀。",
        ]),
        "Arrastra desde la barra superior para mover · Esc para cerrar" => Some([
            "Drag top bar to move · Esc to close",
            "Arraste a barra superior para mover · Esc para fechar",
            "Glissez la barre du haut · Échap pour fermer",
            "Тяните за верхнюю панель · Esc — закрыть",
            "上端をドラッグして移動 · Escで閉じる",
            "拖动顶部栏移动 · Esc 关闭",
        ]),
        "Elige el dibujo del objeto para tasarlo sin identificar" => Some([
            "Pick the item art to price-check it unidentified",
            "Escolha a arte do item para avaliar sem identificar",
            "Choisissez l'icône pour l'estimer non identifié",
            "Выберите иконку предмета для оценки без опознания",
            "未鑑定のまま査定するアイテム画像を選択",
            "选择物品图标以未鉴定状态直接估价",
        ]),
        "Pon el cursor sobre un objeto en PoE 2 y pulsa Ctrl+D" => Some([
            "Hover an item in PoE 2 and press Ctrl+D",
            "Passe o cursor sobre um item no PoE 2 e aperte Ctrl+D",
            "Survolez un objet dans PoE 2 et appuyez sur Ctrl+D",
            "Наведите курсор на предмет в PoE 2 и нажмите Ctrl+D",
            "PoE 2でアイテムにカーソルを合わせてCtrl+D",
            "将鼠标悬停在 PoE 2 物品上并按 Ctrl+D",
        ]),
        "poe.ninja (instantáneo)" => Some([
            "poe.ninja (instant)",
            "poe.ninja (instantâneo)",
            "poe.ninja (instantané)",
            "poe.ninja (мгновенно)",
            "poe.ninja (即時)",
            "poe.ninja (即时参考)",
        ]),
        _ => None,
    };
    match row {
        Some(arr) => arr[idx],
        None => es,
    }
}

pub fn format_scan_btn(view_kind: u8, hk_scan: &str) -> String {
    match (active_lang(), view_kind) {
        (Lang::Es, 1) => format!("Escanear templo ({hk_scan})"),
        (Lang::Es, 2) => format!("Escanear runas ({hk_scan})"),
        (Lang::Es, 3) => format!("Escanear Ritual ({hk_scan})"),
        (Lang::Es, _) => format!("Valorar alijo ({hk_scan})"),
        (Lang::En, 1) => format!("Scan Temple ({hk_scan})"),
        (Lang::En, 2) => format!("Scan Runes ({hk_scan})"),
        (Lang::En, 3) => format!("Scan Ritual ({hk_scan})"),
        (Lang::En, _) => format!("Value Stash ({hk_scan})"),
        (Lang::Pt, 1) => format!("Escanear templo ({hk_scan})"),
        (Lang::Pt, 2) => format!("Escanear runas ({hk_scan})"),
        (Lang::Pt, 3) => format!("Escanear Ritual ({hk_scan})"),
        (Lang::Pt, _) => format!("Avaliar baú ({hk_scan})"),
        (Lang::Fr, 1) => format!("Scanner temple ({hk_scan})"),
        (Lang::Fr, 2) => format!("Scanner runes ({hk_scan})"),
        (Lang::Fr, 3) => format!("Scanner Rituel ({hk_scan})"),
        (Lang::Fr, _) => format!("Évaluer coffre ({hk_scan})"),
        (Lang::Ru, 1) => format!("Скан храма ({hk_scan})"),
        (Lang::Ru, 2) => format!("Скан рун ({hk_scan})"),
        (Lang::Ru, 3) => format!("Скан Ритуала ({hk_scan})"),
        (Lang::Ru, _) => format!("Оценить тайник ({hk_scan})"),
        (Lang::Ja, 1) => format!("神殿スキャン ({hk_scan})"),
        (Lang::Ja, 2) => format!("ルーン検索 ({hk_scan})"),
        (Lang::Ja, 3) => format!("リチュアル ({hk_scan})"),
        (Lang::Ja, _) => format!("スタッシュ査定 ({hk_scan})"),
        (Lang::Zh, 1) => format!("扫描神庙 ({hk_scan})"),
        (Lang::Zh, 2) => format!("扫描符文 ({hk_scan})"),
        (Lang::Zh, 3) => format!("扫描仪式 ({hk_scan})"),
        (Lang::Zh, _) => format!("估值仓库 ({hk_scan})"),
    }
}

pub fn format_which_unid(base_type: &str) -> String {
    match active_lang() {
        Lang::Es => format!("¿Qué {base_type} sin identificar es?"),
        Lang::En => format!("Which unidentified {base_type} is this?"),
        Lang::Pt => format!("Qual {base_type} não identificado é?"),
        Lang::Fr => format!("Quel {base_type} non identifié est-ce ?"),
        Lang::Ru => format!("Какой это неопознанный {base_type}?"),
        Lang::Ja => format!("どの未鑑定 {base_type} ですか？"),
        Lang::Zh => format!("这是哪件未鉴定的 {base_type}？"),
    }
}

pub fn format_search_all_unid(base_type: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Buscar todos los {base_type} sin identificar"),
        Lang::En => format!("Search all unidentified {base_type}"),
        Lang::Pt => format!("Buscar todos os {base_type} não identificados"),
        Lang::Fr => format!("Chercher tous les {base_type} non identifiés"),
        Lang::Ru => format!("Искать все неопознанные {base_type}"),
        Lang::Ja => format!("すべての未鑑定 {base_type} を検索"),
        Lang::Zh => format!("搜索全部未鉴定 {base_type}"),
    }
}

pub fn format_items_count(n: usize) -> String {
    match active_lang() {
        Lang::Es => format!("{n} ítems"),
        Lang::En => format!("{n} items"),
        Lang::Pt => format!("{n} itens"),
        Lang::Fr => format!("{n} objets"),
        Lang::Ru => format!("{n} предм."),
        Lang::Ja => format!("{n} 件"),
        Lang::Zh => format!("{n} 项"),
    }
}

pub fn format_active_league(league: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Liga activa: {league}"),
        Lang::En => format!("Active league: {league}"),
        Lang::Pt => format!("Liga ativa: {league}"),
        Lang::Fr => format!("Ligue active : {league}"),
        Lang::Ru => format!("Активная лига: {league}"),
        Lang::Ja => format!("現在のリーグ: {league}"),
        Lang::Zh => format!("当前赛季: {league}"),
    }
}

pub fn format_last_updated(ts: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Última actualización de precios: {ts} (automática cada 1 h)"),
        Lang::En => format!("Last price update: {ts} (auto every 1 h)"),
        Lang::Pt => format!("Última atualização de preços: {ts} (automática a cada 1 h)"),
        Lang::Fr => format!("Dernière MAJ des prix : {ts} (auto chaque 1 h)"),
        Lang::Ru => format!("Последнее обновление цен: {ts} (авто каждые 1 ч)"),
        Lang::Ja => format!("最終価格更新: {ts} (1時間ごとに自動更新)"),
        Lang::Zh => format!("上次价格更新: {ts} (每 1 小时自动更新)"),
    }
}

pub fn format_scroll_range(start: usize, end: usize, total: usize) -> String {
    match active_lang() {
        Lang::Es => format!("{start}–{end} de {total} (rueda scroll)"),
        Lang::En => format!("{start}–{end} of {total} (scroll wheel)"),
        Lang::Pt => format!("{start}–{end} de {total} (roda do mouse)"),
        Lang::Fr => format!("{start}–{end} sur {total} (molette)"),
        Lang::Ru => format!("{start}–{end} из {total} (колёсико)"),
        Lang::Ja => format!("{start}–{end} / {total} (ホイールでスクロール)"),
        Lang::Zh => format!("{start}–{end} / {total} (滚轮滚动)"),
    }
}

pub fn format_update_prices(hk: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Actualizar precios ({hk})"),
        Lang::En => format!("Update prices ({hk})"),
        Lang::Pt => format!("Atualizar preços ({hk})"),
        Lang::Fr => format!("MAJ des prix ({hk})"),
        Lang::Ru => format!("Обновить цены ({hk})"),
        Lang::Ja => format!("価格更新 ({hk})"),
        Lang::Zh => format!("更新价格 ({hk})"),
    }
}

pub fn format_update_app(hk: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Actualizar ExileOracle ({hk})"),
        Lang::En => format!("Update ExileOracle ({hk})"),
        Lang::Pt => format!("Atualizar ExileOracle ({hk})"),
        Lang::Fr => format!("MAJ ExileOracle ({hk})"),
        Lang::Ru => format!("Обновить ExileOracle ({hk})"),
        Lang::Ja => format!("ExileOracleを更新 ({hk})"),
        Lang::Zh => format!("更新 ExileOracle ({hk})"),
    }
}

pub fn format_size_pct(pct: i32) -> String {
    match active_lang() {
        Lang::Es => format!("Tamaño ({pct}%)"),
        Lang::En => format!("Size ({pct}%)"),
        Lang::Pt => format!("Tamanho ({pct}%)"),
        Lang::Fr => format!("Taille ({pct}%)"),
        Lang::Ru => format!("Размер ({pct}%)"),
        Lang::Ja => format!("サイズ ({pct}%)"),
        Lang::Zh => format!("字体大小 ({pct}%)"),
    }
}

pub fn format_ready_status(hk_scan: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Listo — pulsa {hk_scan} para escanear"),
        Lang::En => format!("Ready — press {hk_scan} to scan"),
        Lang::Pt => format!("Pronto — pressione {hk_scan} para escanear"),
        Lang::Fr => format!("Prêt — appuyez sur {hk_scan} pour scanner"),
        Lang::Ru => format!("Готово — нажмите {hk_scan} для скана"),
        Lang::Ja => format!("準備完了 — {hk_scan} でスキャン"),
        Lang::Zh => format!("就绪 — 按 {hk_scan} 开始扫描"),
    }
}

pub fn format_rows_meta(dt_label: Option<&str>, count: usize, truncated: bool) -> String {
    let trunc = if truncated { tr(" · parcial") } else { "" };
    let rows_part = match active_lang() {
        Lang::Es => format!("{count} filas{trunc}"),
        Lang::En => format!("{count} rows{trunc}"),
        Lang::Pt => format!("{count} linhas{trunc}"),
        Lang::Fr => format!("{count} lignes{trunc}"),
        Lang::Ru => format!("{count} строк{trunc}"),
        Lang::Ja => format!("{count} 件{trunc}"),
        Lang::Zh => format!("{count} 项{trunc}"),
    };
    match dt_label {
        Some(dt) => format!("{dt}  ·  {rows_part}"),
        None => rows_part,
    }
}

pub fn format_theme_applied(name: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Tema aplicado: {name}"),
        Lang::En => format!("Theme applied: {name}"),
        Lang::Pt => format!("Tema aplicado: {name}"),
        Lang::Fr => format!("Thème appliqué : {name}"),
        Lang::Ru => format!("Тема применена: {name}"),
        Lang::Ja => format!("テーマ適用: {name}"),
        Lang::Zh => format!("已应用主题: {name}"),
    }
}

pub fn format_lang_applied(name: &str) -> String {
    match active_lang() {
        Lang::Es => format!("Idioma: {name}"),
        Lang::En => format!("Language: {name}"),
        Lang::Pt => format!("Idioma: {name}"),
        Lang::Fr => format!("Langue : {name}"),
        Lang::Ru => format!("Язык: {name}"),
        Lang::Ja => format!("言語: {name}"),
        Lang::Zh => format!("语言: {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_i18n_languages_roundtrip_and_keys() {
        for lang in [Lang::Es, Lang::En, Lang::Pt, Lang::Fr, Lang::Ru, Lang::Ja, Lang::Zh] {
            set_language(lang);
            assert_eq!(Lang::from_code(lang.code()), lang);
            assert!(!tr("Inicio").is_empty());
            assert!(!tr("Buscar").is_empty());
            assert!(!tr("PRECIO RECOMENDADO DE VENTA").is_empty());
            if lang != Lang::Es {
                assert_ne!(tr("Valorar Todo"), "Valorar Todo");
            }
        }
        set_language(Lang::Es);
    }
}
