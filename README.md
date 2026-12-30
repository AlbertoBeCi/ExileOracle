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
    <img src="https://img.shields.io/badge/License-MIT-b8293d?style=for-the-badge&labelColor=101218" alt="MIT License">
  </a>
</p>

---

**ExileOracle** es una aplicación nativa y ligera en **Rust** para Windows (~30 MB de RAM, 0 % CPU en reposo) pensada como compañero todo-en-uno para **Path of Exile 2**:

- **💎 Price Check instantáneo (`Ctrl + D` o botón de mando como `L3`)**: Tasa cualquier objeto bajo el cursor desde cualquier pestaña o dentro del juego, con búsqueda directa en **Trade 2** y precios instantáneos de `poe.ninja`.
- **🔍 Selector visual de Únicos sin identificar**: Cuando un único sin identificar tiene varias posibilidades en la misma base (como *Diamond*, *Heavy Belt*, *Linen Belt*, etc.), muestra una ventana con el dibujo oficial de cada opción para elegirlo y tasarlo sin tener que identificarlo (o cambiar a *Identificado* con un clic).
- **🗺️ Soporte completo para Waystones y Tablets**: Todas las estadísticas de Waystones (`Tier`, `Revives`, `Item Rarity`, `Monster Rarity`, `Effectiveness`, `Drop Chance`, `Pack Size`) conectadas a los filtros de Trade 2, además de Tablets e implícitos/usos restantes.
- **🎯 Recomendación inteligente de precio**: Algoritmo anclado al suelo real del mercado que filtra precios inflados/muertos y tiene en cuenta la antigüedad de los anuncios, mostrando precio recomendado, venta rápida, venta paciente y confianza.
- **📊 Valoración de Alijo (Público + OCR) e Historial**:
  - Valora todas tus pestañas públicas desde la API oficial de PoE 2 y las pestañas locales (`Currency` / `Essences`) por OCR.
  - Gráfica real **Balance total del día** con comparativa de diferencias reales entre lecturas y tooltip interactivo al pasar el ratón sobre cada punto.
- **📜 Runeshape Combinations & Templo de Alva / Atziri (`F7`)**:
  - Escanea con **Windows OCR** las recompensas de *Runeshape Combinations* (Expedition) y marca la mejor opción.
  - Calcula la ruta más rápida sobre el tablero 9×9 en la consola del Templo.
- **🎮 Soporte para Mando (Xbox) y Teclado**: Navegación completa por los filtros y botones del Price Check con D-Pad / Joystick (`A` para activar, `B` para cerrar, `L3` u otro botón configurable para tasar) y cierre automático al pulsar fuera de la ventana.
- **🎨 Personalización y Estilo Vaal**: nuevo diseño por defecto **ExileOracle** (piedra obsidiana tallada, botones metálicos en oro envejecido y carmesí rubí) más 4 temas clásicos (*Obsidiana*, *Sakura*, *Naranja Oscuro*, *Cyber Neón*), 5 fuentes (incluyendo **Enigmatic** integrada), negrita, tamaño ajustable y formato de divisas (`Div/Ex/Cha`, `Divine/Exalted/Chaos` o `D/E/C`).

## Requisitos
- Windows 10 / 11 (usa **Windows OCR** nativo y Win32 GDI; no requiere instalar Tesseract ni dependencias externas).
- *Path of Exile 2* en modo **Ventana sin bordes (Windowed Fullscreen)** para que los overlays se dibujen encima del juego.

## Uso rápido
Descarga `ExileOracle.exe` desde la [última release](https://github.com/AlbertoBeCi/ExileOracle/releases/latest) y ejecútalo directamente (no necesita instalación).

### Atajos por defecto (personalizables en Ajustes)
- **`Ctrl + D`** (o botón de mando configurable): Price Check del objeto bajo el cursor.
- **`F7`**: Escanea *Runeshape Combinations*, *Templo de Alva* o pestañas *Currency / Essences*.
- **`F9`**: Actualiza los precios de `poe.ninja`.
- **`F10`**: Comprueba e instala actualizaciones desde GitHub (también desde **Ajustes → Actualizar**).
- **`Ctrl + Shift + Q`**: Cierra la aplicación.

### Comandos útiles (opcional desde terminal)
- Actualizar solo la caché de precios (`prices_cache.json`):
  ```powershell
  .\target\release\ExileOracle.exe --refresh-only
  ```
- Probar la detección OCR sobre una imagen local:
  ```powershell
  .\target\release\ExileOracle.exe --test-image ruta\a\captura.jpg
  ```

## Auto-actualización
Al abrir `ExileOracle.exe` (o al pulsar **`F10`** / **Actualizar** en Ajustes), comprueba automáticamente si existe una versión más nueva, descarga el nuevo ejecutable y se reinicia sin perder tu configuración.

## Licencia
Distribuido bajo licencia **MIT** — consulta [LICENSE](LICENSE). *Fan project, not affiliated with Grinding Gear Games.*
