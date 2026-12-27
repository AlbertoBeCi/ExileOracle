#[derive(Debug, Clone, Copy)]
pub struct TempleGuideEntry {
    pub tag: &'static str,
    pub title: &'static str,
    pub detail: &'static str,
}

pub const TEMPLE_GUIDE: &[TempleGuideEntry] = &[
    TempleGuideEntry {
        tag: "ATZIRI",
        title: "Cómo abrir a Atziri",
        detail: "1) Mata a Xipocado (Architect) en Nv 75+ para desbloquear Royal Access.",
    },
    TempleGuideEntry {
        tag: "ATZIRI",
        title: "Regla doble (no exponer Royal Access)",
        detail: "Conecta Royal Access Y Atziri (E1) en el mismo run; entrar solo con Royal Access arriesga perderla.",
    },
    TempleGuideEntry {
        tag: "ATZIRI",
        title: "Puertas cerradas (mitad de salas)",
        detail: "Las puertas de Architect y Royal Access no abren hasta completar la mitad de las salas del templo.",
    },
    TempleGuideEntry {
        tag: "REGLA",
        title: "Cartas Path fijas (y ex-salas)",
        detail: "Las Path no rotan. Una sala destruida convertida en Path conecta salas, pero no admite Path/Generator nuevos.",
    },
    TempleGuideEntry {
        tag: "REGLA",
        title: "Ramas laterales (1 casilla)",
        detail: "Pon salas de contenido a máximo 1 casilla de tu autopista principal para evitar que se destruyan.",
    },
    TempleGuideEntry {
        tag: "REGLA",
        title: "Prohibido salas iguales pegadas",
        detail: "Nunca puedes pegar 2 iguales (Guardhouse-Guardhouse, Commander-Commander, etc.). Úsalo rodeando al socio.",
    },
    TempleGuideEntry {
        tag: "REGLA",
        title: "Sin Path cerca (regla gainsNothing)",
        detail: "Sin un Path adyacente, solo puedes apoyar una sala en otra que mejore o convierta (ej. no 2.ª Armoury en Guardhouse).",
    },
    TempleGuideEntry {
        tag: "REGLA",
        title: "Parejas T-R-T y cadenas",
        detail: "En 1 Guardhouse: NO Spymaster si hay Commander en cadena, NO Armoury+Synthflesh. Parejas Armoury/Alchemy y Thaum/Corrup.",
    },
    TempleGuideEntry {
        tag: "TIP",
        title: "Selección verde del juego",
        detail: "Si seleccionas una carta antes de pulsar F7, RunePOE2 lee bordes verdes y detecta Paths convertidos.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Guardhouse (Garrison)",
        detail: "Conecta a: Path, Commander, Armoury, Synthflesh (solo Tier I), Spymaster. T3 con Commander+Armoury.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Commander's Chamber",
        detail: "Conecta a: Path, Guardhouse, Transcendent. T2=2, T3=3 Guardhouse/Transcendent (NO con Spymaster en cadena).",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Armoury (Depot)",
        detail: "Conecta a: Path, Bronzeworks, Alchemy, Legion, Guardhouse. Máx. 1 Armoury por socio (bidireccional).",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Bronzeworks (Smithy)",
        detail: "Conecta a: Path, Golem Works, Armoury. T2 = Golem Works o Generator (3-5 casillas), T3 = ambos.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Generator (Dynamo)",
        detail: "Exige salida directa de Path original (no convertida). Conecta a Thaumaturge y Sacrificial; energiza 3-5 casillas.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Prosthetic Research (Synthflesh)",
        detail: "SOLO convierte Guardhouse Tier I (-> Transcendent Barracks). Ponla ANTES que Commander o Armoury.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Flesh Surgeon",
        detail: "SOLO conecta a: Path o Synthflesh Lab. Sube Tier junto a Synthflesh (T2/T3).",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Spymaster's Study",
        detail: "Conecta a: Path, Guardhouse (-> Legion Barracks), Legion. Prohibido junto a cadena con Commander.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Golem Works (Workshop)",
        detail: "Conecta a: Path, Bronzeworks. T2=1 Generator, T3=2. Meta-buff a Dynamo/Synthflesh/Surgeon/Transc/Alchemy.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Alchemy / Thaumaturge / Corruption",
        detail: "Alchemy: Path/Thaum/Armoury. Thaum: Path/Sacrif/Alchemy/Generator/Corruption. Parejas T-R-T bidireccionales.",
    },
    TempleGuideEntry {
        tag: "SALA",
        title: "Sacrificial Chamber / Sealed Vault",
        detail: "Sacrificial: ÚNICA (máx. 1/templo), Path/Dynamo/Corrup/Thaum. Sealed Vault: SOLO Path (+25% Rarity).",
    },
];
