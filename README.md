# Dynamic Atrio

La isla de escritorio de **Atrio** para Windows: una isla dinámica en la parte de arriba de la pantalla, con música, Focus, tareas, archivos, sistema y, desde la fase 2, todo lo de Atrio (avisos, redes, tareas, notas, Diseños, Viajes).

Es una copia (fork) de [Oyenza Studio](https://github.com/lucacadalora/oyenza-studio) de Jatevo Labs, bajo licencia MIT. Del original se conservan el código, sus animaciones y su optimización. No se usan su nombre, su logo ni el personaje Oyen, que no están cubiertos por la licencia MIT. La licencia original está en [LICENSE](LICENSE) y las de terceros en [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). El README original está en [docs/README-oyenza-studio.md](docs/README-oyenza-studio.md).

## Qué cambia respecto al original

- Nombre, ícono y nombres internos propios (carpetas `%APPDATA%\DynamicAtrio`, mutex, clases de ventana, inicio con Windows), así que puede convivir con Oyenza Studio instalado.
- Sin actualizaciones automáticas de Oyenza (instalarían Oyenza Studio encima). Las de Dynamic Atrio llegarán desde Atrio.
- En español.
- Temas: los cinco originales (Clásico, Crema, Cristal, Píldora, Diorama) más **Atrio día** y **Atrio noche**, con la letra DM Sans de Atrio. Crema es el tema Oyen sin el gato.
- Ajustes avanzados con los colores, la letra y el ícono de Atrio.
- **Ctrl+Alt+H** o el menú de la bandeja ocultan la isla por completo.
- Sin cuenta Oyenza: lo que era "Pro" (uso de IA, descargador) funciona en tu PC sin pagar.
- Conectada con Atrio (pestaña Hoy: publicaciones, tareas y vuelos del día; se conecta con un código que apruebas en atrio.rastudio.com.mx/isla).
- Focus registra cada bloque terminado en un proyecto de Diseños: elige el proyecto en la línea "Proyecto" de Focus y el tiempo llega a las horas del proyecto y al historial de Pomodoro de Diseños. Si Atrio no responde, los bloques esperan en la isla y se reintentan.
- Focus en vivo con Diseños: lo que inicias, pausas o terminas en la isla se ve en Diseños en todos tus dispositivos, y con Focus abierto la isla muestra la sesión de Diseños con "Tomar aquí".
- Versiones e historial de cambios en Ajustes > Acerca de (`crates/poni-core/src/changelog.rs`).
- Quitados: rezos, bolsa de Indonesia, cafeína, IELTS, dinero y pasos de Oyenza, lecturas en japonés, grabadora de Oyenza. Las notas de reuniones vuelven en la fase 2, escritas por Atrio.

## Compilar

```
cargo test -p poni-core -p studio-usage -p studio-diorama
cargo wbuild            # desde Linux/macOS con mingw-w64: target/x86_64-pc-windows-gnu/release/poni.exe
cargo build -p poni --release   # en Windows con Rust y MSVC
```
