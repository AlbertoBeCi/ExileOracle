<p align="center">
  <img src="assets/exileoracle_banner.jpg" alt="ExileOracle — Path of Exile 2 Companion" width="100%">
</p>

<p align="center">
  <a href="https://github.com/AlbertoBeCi/ExileOracle/releases/latest">
    <img src="https://img.shields.io/github/v/release/AlbertoBeCi/ExileOracle?style=for-the-badge&color=d4af37&labelColor=101218" alt="Latest Release">
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=for-the-badge&labelColor=101218" alt="Windows 10/11">
  <img src="https://img.shields.io/badge/Rust-Native-dea584?style=for-the-badge&labelColor=101218" alt="Rust">
  <img src="https://img.shields.io/badge/RAM-~30%20MB-22c55e?style=for-the-badge&labelColor=101218" alt="Low RAM">
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/Open%20Source-MIT-b8293d?style=for-the-badge&labelColor=101218" alt="Open Source MIT License">
  </a>
</p>

---

**ExileOracle** es una aplicación **100 % de código abierto**, nativa y ultraligera en **Rust** para Windows (~30 MB de RAM, 0 % CPU en reposo), diseñada como compañero todo-en-uno para **Path of Exile 2**.

## Resumen de lo que hace

- **💎 Price Check instantáneo (`Ctrl + D` o mando):** Tasa cualquier objeto bajo el cursor usando la API oficial de **Trade 2** y precios de `poe.ninja`, con recomendación inteligente de precio, selector visual de únicos sin identificar y soporte completo para Waystones, Tablets y joyas (*From Nothing*, etc.).
- **📊 Rastreador de Alijo (`F7` + Valorar Todo):** Valora tus pestañas privadas (*Currency*, *Essences*) en local mediante OCR y tus pestañas públicas desde la API de Trade 2, combinándolo todo en un dashboard con **gráfica de progreso**, **donut 3D de desglose por categorías**, filtros por pestaña y buscador en vivo.
- **🏠 Teletransporte instantáneo al Hideout (`F5`):** Abre el chat, escribe `/hideout` y pulsa Enter de forma automática e instantánea (compatible con cualquier distribución de teclado).
- **📜 Expedition · Runeshape OCR y Rumores (`F7`):** Lee las recompensas de *Runeshape Combinations* con **Windows OCR** y señala la mejor combinación, además de incluir la lista ordenada de *Rumores*.
- **🏛️ Templo Vaal / Atziri (`F7`):** Calcula la ruta óptima en el tablero 9×9 desde la consola del Templo e incluye guía de sinergias y reglas.
- **🎨 Interfaz redimensionable, 6 temas y 7 idiomas:** Incluye el tema **ExileOracle** (Reliquia Vaal) y **Bento Glass** (gradient mesh naranja/magenta/púrpura, tarjetas *glassmorphism* y botones *neumorphism*), además de *Obsidiana*, *Sakura*, *Naranja Oscuro* y *Cyber Neón*.
- **🎮 Soporte completo de teclado y mando (Xbox):** Navegación, selección de filtros y atajos configurables tanto en teclado como en mando.
- **🔄 Auto-actualización:** Comprueba y descarga nuevas versiones desde GitHub Releases con un clic.

> **Código abierto (Open Source · Licencia MIT):** Todo el código fuente de ExileOracle es público y auditable en este repositorio (`src/`). No contiene telemetría oculta ni binarios cerrados: puedes revisar cada línea o compilar tu propio `.exe` directamente con Rust.

---

## Requisitos

- **Windows 10 / 11** (utiliza **Windows OCR** nativo y Win32 GDI; no requiere instalar Tesseract ni dependencias externas).
- **Path of Exile 2** configurado en modo **Ventana sin bordes (Windowed Fullscreen)** para que los overlays se muestren encima del juego.

---

## Instalación

### Opción A: Descargar el ejecutable (más rápido)

1. Ve a la [última release en GitHub](https://github.com/AlbertoBeCi/ExileOracle/releases/latest) y descarga **`ExileOracle.exe`**.
2. Colócalo en una carpeta propia (por ejemplo `C:\Juegos\ExileOracle\ExileOracle.exe`), ya que junto al ejecutable guardará su configuración (`config.json`) y cachés locales (`prices_cache.json`, `stash_cache.json`, etc.).
3. Haz doble clic en `ExileOracle.exe` para iniciarlo.

#### ⚠️ Aviso de Windows ("Windows protegió su PC" / SmartScreen)

Al abrir `ExileOracle.exe` por primera vez, es normal que Windows muestre la pantalla azul de **Microsoft Defender SmartScreen** (*"Windows protegió su PC — Aplicación no reconocida"*).

- **¿Por qué ocurre?** Porque los certificados de firma digital para ejecutables de Windows tienen un coste anual elevado y este es un proyecto gratuito y **100 % de código abierto**.
- **Cómo abrirlo:**
  1. Pulsa en **"Más información"** (*More info*).
  2. Pulsa en **"Ejecutar de todas formas"** (*Run anyway*).
- **Si prefieres máxima seguridad:** puedes inspeccionar todo el código fuente en la carpeta `src/` y compilar el binario tú mismo con la **Opción B**.

### Opción B: Compilar desde el código fuente (100 % auditable)

Requiere tener [Rust](https://rustup.rs/) instalado:

```powershell
git clone https://github.com/AlbertoBeCi/ExileOracle.git
cd ExileOracle
cargo build --release
```

El ejecutable compilado quedará en `target\release\ExileOracle.exe`.

---

## Instrucciones de uso

### Primeros pasos

1. Abre **ExileOracle.exe** y pon **Path of Exile 2** en **Ventana sin bordes**.
2. *(Opcional, para valorar pestañas públicas y evitar límites de peticiones)* Entra en **Ajustes** dentro de ExileOracle y rellena:
   - **Cuenta PoE 2** (`Nombre#1234`)
   - **POESESSID** (tu cookie de sesión de `pathofexile.com`, usada únicamente en local para consultar la API oficial de Trade 2)
   - **Excluir en Valorar todo** (por defecto ignora `uniques, únicos, unique`).
3. En la barra lateral izquierda elige el modo según lo que estés haciendo (`Alijo`, `Runas` o `Templo`).

### Atajos por defecto (todos personalizables en Ajustes)

| Atajo | Acción |
| :--- | :--- |
| **`Ctrl + D`** *(o botón de mando, ej. `L3`)* | **Price Check:** tasa el objeto que tienes bajo el cursor dentro del juego. |
| **`F5`** | **Hideout instantáneo:** abre el chat, escribe `/hideout` y pulsa Enter. |
| **`F7`** | **Escanear / Valorar:** según la pestaña activa en ExileOracle, analiza tu pestaña local (*Currency* / *Essences*), *Runeshape Combinations* o el *Templo Vaal*. |
| **`F9`** | **Actualizar precios:** descarga la última tabla de precios desde `poe.ninja`. |
| **`F10`** | **Buscar actualización:** comprueba e instala la última versión desde GitHub Releases. |
| **`Ctrl + Shift + Q`** | Cierra ExileOracle al instante. |

---

## Funcionalidades en detalle

### 1. Price Check inteligente (`Ctrl + D` / Mando)
- **Búsqueda directa en Trade 2 + caché local `poe.ninja`:** muestra al instante el valor de mercado de Divisas, Fragmentos, Runas, Esencias y Únicos, junto con listados reales de Trade 2 en vivo.
- **Estimación de precio anclada al suelo real:** filtra anuncios muertos o manipulados, pondera por antigüedad y calcula **Precio recomendado**, **Venta rápida**, **Venta paciente** y nivel de confianza.
- **Únicos sin identificar:** si una base única tiene varios posibles resultados (como *Diamond*, *Heavy Belt*, *Linen Belt*, etc.), abre un selector visual con el arte oficial de cada único para tasarlo sin identificarlo.
- **Soporte avanzado de mods y bases:**
  - *Waystones* (`Tier`, `Revives`, `Item Rarity`, `Monster Rarity`, `Effectiveness`, `Drop Chance`, `Pack Size`).
  - *Tablets* (implícitos y usos restantes).
  - Joyas con mods de opción/keystone (*From Nothing* — `Passives in Radius of ...`).
  - Objetos *Mágicos*, *Cultivated Vaal Uniques*, ranuras de runas, DPS total/físico/elemental, armadura/evasión/escudo y prefijos/sufijos libres.
- **Vista previa completa:** pulsa el icono del ojo en cualquier listado para ver sus mods e implícitos completos.
- **Mando (Xbox):** navega por los filtros y resultados con D-Pad/Joystick (`A` para activar/desactivar, `B` para cerrar).

### 2. Rastreador del Alijo (`F7` + Valorar Todo)
- **Pestañas privadas en local (`F7`):** analiza tus pestañas de **Currency** (incluso con un objeto colocado en el hueco central de crafteo) y **Essences** usando captura de pantalla + **Windows OCR**, sin necesidad de hacerlas públicas.
- **Pestañas públicas (`Valorar Todo`):** consulta todas tus pestañas públicas en Trade 2 respetando las pestañas excluidas y los *rate limits* de GGG.
- **Caché combinado y persistente:** todas las pestañas valoradas se combinan en el dashboard (**Desglose de valor** en Donut 3D + **Detalles de la instantánea** con chips filtrables por cada pestaña y buscador en tiempo real) y **no se pierden al cambiar de día (00:00)**, calculando el delta real de cada lectura.
- **Botón `Reset` seguro:** abre una ventana de confirmación (*"Esto borrará todo el progreso"*) con cuenta atrás de **10 segundos** antes de habilitar el botón **Borrar todo**.

### 3. Teletransporte al Hideout (`F5`)
- Al pulsar la tecla configurada (`F5` por defecto), ExileOracle enfoca PoE 2 si es necesario, abre el chat con `Enter`, envía `/hideout` mediante eventos Unicode (independiente del idioma del teclado) y confirma con `Enter` en ~28 ms.

### 4. Expedition · Runeshape Combinations y Rumores
- En modo **Runas**, pulsar **`F7`** con *Runeshape Combinations* abierto detecta cada fila por OCR, la valora con `poe.ninja` y marca la mejor opción (`BEST`).
- La pestaña **Rumores** ofrece la tabla completa de *Expedition 1.0* ordenada por tier (`S+` a `C`).

### 5. Templo Vaal · Alva / Atziri
- En modo **Templo**, pulsar **`F7`** lee el tablero 9×9 y las cartas disponibles y calcula la ruta óptima hacia Atziri evitando bloqueos e indicando sinergias.
- Incluye una pestaña con la guía rápida de salas y reglas.

### 6. Personalización, ventana redimensionable e idiomas
- **Ventana redimensionable y maximizable:** al estirar o maximizar la ventana se amplían las columnas de la tabla, la gráfica y los paneles para leer todos los textos sin recortes.
- **6 temas visuales:** *ExileOracle* (piedra Vaal tallada), *Bento Glass* (malla naranja/magenta/púrpura, cristal esmerilado y botones neumórficos), *Obsidiana*, *Sakura Kawaii*, *Naranja Oscuro* y *Cyber Neón*.
- **Tipografía y formato:** 5 fuentes (incluyendo *Enigmatic* integrada), negrita global, tamaño ajustable, formato de divisas (`Div/Ex/Cha`, `Divine/Exalted/Chaos` o `D/E/C`) y **7 idiomas** (`ES`, `EN`, `PT`, `FR`, `RU`, `JA`, `ZH`).

### 7. Comandos opcionales desde terminal

- Actualizar solo la caché de precios (`prices_cache.json`):
  ```powershell
  .\ExileOracle.exe --refresh-only
  ```
- Probar la detección OCR sobre una imagen local:
  ```powershell
  .\ExileOracle.exe --test-image ruta\a\captura.jpg
  ```

---

## Licencia

Distribuido bajo licencia **MIT** — consulta [LICENSE](LICENSE). El código fuente completo está disponible públicamente en este repositorio.  
*Fan project, not affiliated with Grinding Gear Games.*
