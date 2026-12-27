<div align="center">

# EmuHub

**Tu colección retro, lista para jugar.**
Un lanzador de código abierto para tus juegos, que prepara lo que haga falta para abrirlos. Pensado para el sofá y el mando.

[Descargar](../../releases) · [Empezar](#empezar) · [Jugar con amigos](#jugar-con-amigos) · [Compilar](#compilar-desde-el-código)

![EmuHub](docs/screenshot.png)

</div>

---

- **Lo último que jugaste, lo primero.** Una pantalla limpia con tus juegos en grande; el resto, en la
  colección, por consola, favoritos o nombre. Tema claro y oscuro, según tu escritorio. Las portadas se descargan solas de [libretro-thumbnails](https://github.com/libretro-thumbnails)
  si quieres, o pones las tuyas.
- **No necesitas tener nada instalado.** Elige la carpeta de tus juegos: EmuHub reconoce de qué consola es cada
  uno, baja un emulador para cada consola de la web de sus autores y lo deja configurado, con el mando puesto.
  Nada se descarga hasta que tú lo dices, y puedes usar tus propios programas en su lugar.
- **Todo con el mando.** Buscar, escribir, elegir carpetas y cambiar los ajustes, sin menús desplegables ni
  ventanas. También vale el teclado o el ratón. Los botones en pantalla son los del mando que tengas en
  la mano: Xbox, PlayStation, Nintendo o teclado.
- **Comprueba antes de jugar.** Si a un juego le falta el emulador o un archivo de la consola, te dice qué es y lo
  resuelve allí mismo.
- **Partidas en línea sin que tu amigo tenga el juego**, con [Sunshine](https://github.com/LizardByte/Sunshine)
  y [Moonlight](https://moonlight-stream.org).
- **Un programa nativo en Rust**, sin navegador dentro. Se actualiza solo.

## Empezar

1. **Descarga** el programa de tu sistema desde [Releases](../../releases): `EmuHub-windows-x64.exe` o
   `EmuHub-linux-x86_64`, y ábrelo.
2. Elige por dónde empezar:
   - **Jugar mis juegos**: di en qué carpeta están. EmuHub te enseña lo que ha encontrado y lo que va a bajar, y
     con **Preparar todo** lo instala. Puedes ir jugando mientras termina.
   - **Entrar a la sala de un amigo**: pega su enlace. No hace falta que tengas el juego ni un emulador.
   - **Todavía no tengo juegos**: elige tus consolas, y EmuHub crea una carpeta para cada una en `~/ROMs`.
3. Elige un juego y pulsa A, ✕ o Intro.

La primera vez, **Windows** avisa de que el programa no está firmado (*Más información → Ejecutar de todas
formas*) y en **Linux** hay que darle permiso (`chmod +x EmuHub-linux-x86_64`). Para **macOS** no hay
descarga: se [compila en un Mac](#compilar-desde-el-código).

### Los emuladores

EmuHub no lleva emuladores dentro: los baja de las publicaciones de sus autores cuando los necesitas, comprueba
que son los que deben ser y los guarda en una carpeta suya, sin permisos de administrador. La excepción es Windows
con DuckStation, PCSX2 y RPCS3: si a tu equipo le falta el Visual C++ de Microsoft, EmuHub lo baja de Microsoft y
Windows te pide permiso una vez.

| Consola | Con un botón |
|---|---|
| NES | Mesen |
| SNES | Snes9x en Windows, Mesen en Linux |
| Nintendo 64 | Rosalie's Mupen GUI |
| Game Boy, Game Boy Color y Advance | mGBA |
| PlayStation 1, 2 y 3 | DuckStation, PCSX2 y RPCS3 |
| PSP | PPSSPP |
| Dreamcast | Flycast |
| GameCube, Wii, DS y Mega Drive | Todavía no: con un programa tuyo |

En **Ajustes → Complementos** ves cada uno, lo actualizas o lo quitas; tus partidas se quedan. Ahí mismo, **Usar
un programa mío** sirve para el que ya tengas: EmuHub no revisa qué hay instalado en tu equipo. Reconoce y
configura solo, además de los de arriba, bsnes, simple64, Mupen64Plus, ares, Dolphin, melonDS y RetroArch;
cualquier otro lo configuras tú.

Los ajustes de cada emulador tienen:

- las consolas que abre. Si varios valen para una, eliges cuál se usa, y puedes cambiarlo en un juego concreto;
- si abre los juegos a pantalla completa;
- los argumentos, con la orden exacta que se va a ejecutar a la vista;
- variables de entorno, carpeta de trabajo y carpeta de datos, para casos especiales;
- su BIOS o firmware, y si es válido.

Dos cosas que conviene saber: RPCS3 empieza con el teclado, así que la primera vez hay que elegir el mando en su
menú *Pads*; y en Linux, unos pocos juegos de SNES con un chip especial, como Super Mario Kart, piden a Mesen el
archivo de ese chip.

### Juegos, BIOS y firmware

EmuHub **no incluye ni distribuye juegos, BIOS ni firmware**: usa copias propias o juegos libres. Cuando a
un juego le falta uno de esos archivos, elige la carpeta donde lo tengas: EmuHub comprueba que valga y lo pone
aquí, de donde lo copia a cada emulador (en Windows, `~` es tu carpeta de usuario):

```
~/ROMs/bios/
├── ps1/    BIOS de PS1, p. ej. scph5501.bin
├── ps2/    BIOS de PS2
└── ps3/    PS3UPDAT.PUP, gratis en la web de PlayStation
```

### Si vienes de una versión anterior

Se conserva todo: juegos, favoritos, tiempo jugado, portadas y ajustes. Los emuladores que EmuHub descargó
siguen en tu equipo y se usan como los demás.

### Controles

| | Teclado | Xbox | PlayStation |
|---|---|---|---|
| Moverse | Flechas | Cruceta o stick | Cruceta o stick |
| Elegir / volver | Intro / Esc | A / B | ✕ / ○ |
| Opciones del juego | M | X | □ |
| Favorito | F | Y | △ |
| Cambiar de consola o de sección | Q / E | LB / RB | L1 / R1 |
| Sentarse a jugar | Q | LB + RB | L1 + R1 |
| Saltar de letra | RePág / AvPág | LT / RT | L2 / R2 |
| Ordenar la colección | S | View | Share |
| Ajustes | F10 | Menu | Options |
| Buscar | / | | |
| Pantalla completa | F11 | | |

Abajo siempre se ve qué hace cada botón. Para escribir sale un teclado que se maneja con el mando; si usas el
del equipo, escribe directamente. En un mando de Nintendo, A elige y B vuelve, como en sus consolas.

Si algo no va, el registro está en `~/.config/emuhub/emuhub.log` (en Windows, `%AppData%\emuhub\emuhub.log`).

## Jugar con amigos

A cualquier juego con multijugador local. **Solo el anfitrión necesita el juego**: su equipo lo ejecuta y emite
la imagen y el sonido; el invitado lo ve y envía su mando.

La primera vez, EmuHub instala lo que le toca a cada uno y nada más:

- **Quien entra**: [Moonlight](https://moonlight-stream.org). Sin cuenta ni permisos de administrador.
- **Quien invita**: [Sunshine](https://github.com/LizardByte/Sunshine), y lo necesario para crear los mandos de sus
  amigos: en Windows, el controlador [ViGEmBus](https://github.com/nefarius/ViGEmBus), y en Linux, un permiso. El
  sistema te pregunta antes. Si dices que no, puedes abrir la sala solo para mirar.

Los configura aparte de los tuyos y los cierra al terminar.

1. **Anfitrión**: en Inicio, **Jugar con amigos → Abrir una sala**. No hace falta elegir juego todavía. Envía el
   enlace o el código.
2. **Invitado**: pulsa el enlace, o pega el código en **Unirse a la sala de un amigo**. Verá EmuHub mientras
   elegís juego.
3. Al abrir un juego, quien quiera jugar pulsa **L + R** en su mando y ocupa el primer sitio libre; con **B** lo
   deja y se queda mirando. El anfitrión puede liberar el sitio de cualquiera, y es quien pulsa **Empezar**.

La sala sigue abierta de un juego a otro, con los mismos sitios, hasta que la cierres. La misma pantalla de
sitios sale sin sala cuando tienes dos mandos o más y el juego es para varios.

Lo que conviene saber:

- **Cuántos juegan**: EmuHub lo sabe de miles de juegos de NES, SNES, Mega Drive y N64, y de los de PS1 si usas
  DuckStation. De los demás supone los de la consola. Si se equivoca, corrígelo en **Máximo** y se acordará.
- **Quién es cada jugador**: con DuckStation, PCSX2 y RetroArch, EmuHub da a cada uno el mando de su sitio, y
  con más de dos activa el multitap (en RetroArch, con los núcleos Nestopia y Snes9x). Al cerrar el juego, la
  configuración del emulador vuelve a como estaba. En los demás lo decide el orden en que se conectaron los
  mandos, y la pantalla de sitios lo avisa.
- **Los mandos de los invitados no mueven los menús** de EmuHub: solo sirven para sentarse y levantarse. Quien
  llega con el juego empezado mira, y puede jugar en el siguiente.
- **El invitado ve toda tu pantalla** mientras la sala está abierta. Por eso EmuHub se queda a pantalla completa
  detrás del juego, y no se ve tu escritorio al cambiar de uno a otro; las notificaciones sí se ven. Con varios
  monitores, se emite el principal.
- **Sonido**: en Linux, el invitado oye solo el juego (necesita `pactl`). En Windows, todo lo que suene.
- **En la misma red o con una VPN** no hay que configurar nada.
- **Por internet**, los dos equipos se conectan directamente con un túnel cifrado, sin abrir puertos. Para
  encontrarse usan un *servidor de salas* gratuito que montas con un botón: [`signal/`](signal/README.md). Solo
  lo configura el anfitrión. Si las dos redes usan NAT simétrico (a veces, con datos móviles) no conectarán:
  prueba otra red o una VPN.
- **Seguridad**: cada sala tiene su PIN y su secreto dentro de la invitación, y caducan al cerrarla. Tras cinco
  intentos fallidos no entra nadie más.
- **Anfitrión en Linux**: el permiso es una regla en `/etc/udev/rules.d/60-emuhub.rules`, la misma que instalan
  los paquetes de Sunshine. En GNOME y KDE, el escritorio pregunta si quieres compartir la pantalla.
- **macOS**: solo como invitado, con tu propio Moonlight y pegando el enlace en EmuHub.

¿Por qué no Steam Remote Play? Está comparado, junto a lo que vendría después, en
[docs/juego-remoto.md](docs/juego-remoto.md).

## Compilar desde el código

Con [Rust](https://rustup.rs) y, en Linux, `libasound2-dev` y `libudev-dev`:

```bash
cargo run -p emuhub                  # desarrollo
cargo test --workspace               # pruebas
cargo xtask packages                 # comprueba lo que EmuHub descarga
cargo xtask dist linux-amd64         # programa para publicar, en dist/
cargo xtask dist windows-amd64       # en Windows, con las herramientas de C++ de Visual Studio
cargo xtask dist darwin-arm64        # en un Mac (o darwin-amd64)
```

| | |
|---|---|
| `crates/core` | biblioteca, catálogo de emuladores, complementos, reconocimiento de juegos, BIOS, lanzamiento y actualizaciones |
| `crates/remote` | salas: invitaciones, túnel, Sunshine y Moonlight |
| `crates/app` | la ventana, con [egui](https://github.com/emilk/egui), los mandos y los sitios |
| `signal` | servidor de salas, un Cloudflare Worker también en Rust |
| `xtask` | compila y publica las versiones |

**Añadir un emulador al catálogo** es añadir una entrada a
[`catalog.json`](crates/core/data/catalog.json): cómo se llama su programa, qué consolas abre y con qué
argumentos. No hace falta programar.

**Lo que se instala con un botón** está en [`packages.json`](crates/core/data/packages.json): la dirección de cada
archivo, su tamaño y su suma de comprobación. Las copias instaladas leen esa lista de `main` antes de descargar,
así que cambiar una versión no pide publicar otro EmuHub: edita la entrada y la fecha, y comprueba el resultado
con `cargo xtask packages`. Solo se aceptan direcciones del mismo proyecto que ya tenía cada uno.
[`packages.yml`](.github/workflows/packages.yml) lo comprueba cada semana.

Tus datos están en `~/.config/emuhub/` (en Windows, `%AppData%\emuhub`): `library.json` y `covers/`. Los complementos, en `~/.local/share/emuhub/packages/` (`%LocalAppData%\emuhub\packages`).

### Publicar una versión

Cambia `version` en `Cargo.toml` y sube su tag (`git tag v0.3.0 && git push --tags`).
[`release.yml`](.github/workflows/release.yml) prueba, compila Linux y Windows, y crea la release con
`latest.json`, que es lo que leen las copias instaladas para actualizarse. Para añadir macOS, en un Mac y con
el mismo tag: `cargo xtask dist darwin-arm64 && cargo xtask publish v0.3.0`.

## Licencias

EmuHub se publica bajo licencia [MIT](LICENSE). La tipografía Figtree, bajo la
[SIL Open Font License](crates/app/assets/fonts/OFL.txt). La lista de
[cuántos juegan a cada juego](crates/core/data/players.txt) sale de la
[base de datos de libretro](https://github.com/libretro/libretro-database), bajo
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Los emuladores, Sunshine, Moonlight y
ViGEmBus son programas aparte, cada uno con su licencia; EmuHub no los distribuye, los baja de sus autores. DuckStation
y Snes9x no permiten el uso comercial.

EmuHub no está afiliado a Nintendo, Sony, Sega ni Microsoft. Las marcas pertenecen a sus dueños.
