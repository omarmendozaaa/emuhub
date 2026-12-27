# Juego remoto: ¿Steam o Sunshine?

Investigado en diciembre de 2026. La pregunta: ¿puede EmuHub usar el *Remote Play* de Steam, con Steam
abierto, en lugar de Sunshine y Moonlight? ¿Y conviene más que Sunshine con un control de mandos propio?

**Conclusión: no conviene cambiar.** Steam sirve como alternativa manual, no como base de las salas de
EmuHub. Lo que falla hoy en las salas no es el vídeo, sino el reparto de mandos, y eso se arregla mejor
dejando el vídeo a Sunshine y enviando los mandos por un canal propio.

## Qué ofrece Steam

| | Steam Remote Play Together | Sunshine + Moonlight (hoy) | Sunshine + mandos propios |
|---|---|---|---|
| Juegos que no son de Steam | sin soporte oficial | sí | sí |
| Abrir la sala desde EmuHub | no hay API para programas ajenos a Steam | sí | sí |
| Qué necesita el invitado | Steam (y cuenta, salvo con enlace) | EmuHub, que instala Moonlight | EmuHub, que instala Moonlight |
| Elegir el sitio de cada uno | desde la interfaz de Steam | en DuckStation, PCSX2 y RetroArch | en todos los que lean mandos |
| Atravesar routers | servidores de Valve | túnel propio y servidor de salas | igual |
| Linux con Wayland | irregular | sí | sí |

- **Los emuladores quedan fuera del soporte oficial.** Valve dice que emitir juegos que no son de Steam
  [«puede funcionar, pero no está soportado»](https://help.steampowered.com/en/faqs/view/0689-74B8-92AC-10F2),
  y *Remote Play Together* se activa solo en juegos de su catálogo
  [marcados con multijugador local](https://partner.steamgames.com/doc/features/remoteplay).
- **EmuHub no podría abrir la sala por su cuenta.** Las invitaciones se crean con
  [`ISteamRemotePlay`](https://partner.steamgames.com/doc/api/ISteamRemotePlay), que pide un AppID propio:
  habría que publicar EmuHub en Steam.
- **El atajo conocido está roto.** [RemotePlayWhatever](https://github.com/m4dEngi/RemotePlayWhatever) hace
  pasar cualquier programa por un juego de Steam. Su propio README avisa de que no funciona como debería por
  cambios en el cliente de Steam, y arrastra desde hace años
  [invitados cuyo mando no llega al juego](https://github.com/m4dEngi/RemotePlayWhatever/issues/7).
- **En Linux es irregular**: hay informes de [pantalla negra en Wayland](https://bugs.kde.org/show_bug.cgi?id=481290)
  y de [mandos que dejan de responder](https://github.com/ValveSoftware/steam-for-linux/issues/9081) incluso en
  juegos de Steam.

Si un grupo prefiere Steam, el camino más corto es
[RetroArch desde Steam](https://www.libretro.com/index.php/category/steam/), que tiene AppID propio. Sus autores
dicen que admite Remote Play, sin garantizar cómo de bien va. Queda fuera de EmuHub y no cubre PS2 ni PS3.

## Dónde falla lo que hay

Sunshine crea el mando del invitado cuando Moonlight se lo anuncia, y los emuladores numeran los mandos según
aparecen. Desde la 0.3, la sala se abre antes que el juego y cada uno elige su sitio con L + R, así que los mandos
ya están cuando el emulador arranca. Queda esto:

1. EmuHub solo puede fijar quién es cada jugador en los emuladores cuya configuración sabe escribir (DuckStation,
   PCSX2 y RetroArch). En los demás decide el orden, y el mando de quien solo mira también cuenta.
2. Nadie puede sentarse ni levantarse con el juego en marcha: el emulador ya ha repartido los mandos.

## La propuesta: vídeo de Sunshine, mandos de EmuHub

1. Al abrir la sala, el anfitrión crea **un mando virtual por sitio**, en orden y con nombre fijo
   («EmuHub J2», «EmuHub J3»…), antes de que entre nadie.
2. El EmuHub del invitado lee su mando y envía el estado completo por el túnel que ya existe, en un canal
   propio: un paquete pequeño cada vez que cambia algo y otro cada pocos milisegundos, con número de orden.
   Si se pierde uno, el siguiente lo corrige; si dejan de llegar, el mando se suelta.
3. El anfitrión lo escribe en el mando de ese sitio. Cambiar a alguien de sitio es cambiar a qué mando
   escribe: no toca el emulador y vale en mitad de la partida.
4. Sunshine se abre con `controller = disabled`, para que no haya mandos repetidos.

Eso da sitios en **todos** los emuladores, también en mitad de la partida, con el mismo código para todos.

**Lo que cuesta:**

- **Linux**: `uinput`, el mismo permiso que EmuHub ya pide para Sunshine. Es la parte sencilla.
- **Windows**: crear mandos exige un driver. [ViGEmBus está retirado](https://docs.nefarius.at/projects/ViGEm/End-of-Life/)
  y no recibe cambios, aunque es el que se usa hoy. Conviene aislarlo para poder sustituirlo.
- **Vibración**: hay que devolverla por el mismo canal.
- **Moonlight tiene el foco** en el equipo del invitado, así que EmuHub debe leer el mando en segundo plano, y
  hay que comprobarlo en cada sistema.

**Orden sugerido**: primero Linux con un invitado, medir la latencia frente a la de Moonlight, y después Windows.
No está implementado: hacen falta dos equipos, mandos reales y acceso a `/dev/uinput` para darlo por bueno.
