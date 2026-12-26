# Was noch stört, und Ideen

*Stand 26. Dezember 2026. Hier steht, was am Spiel noch nicht zufriedenstellt, und was daraus werden könnte. Was beschlossen und geplant ist, steht in [PLAN.md](../PLAN.md). Was schon gebaut ist, steht in [history.md](history.md).*

## Der Eindruck

Das Spiel fühlt sich noch nicht richtig an, ohne dass es die eine Ursache gibt. Es sind Kleinigkeiten an vielen Stellen. Mit der richtigen Kamera und Vegetation sieht die Welt schon sehr gut aus.

An der Geschwindigkeit liegt es nicht. Gespielt wird mit höchstens 120 FPS, und dafür reicht sie. Die Bildrate bleibt trotzdem frei einstellbar.

## Das Vorbild

Minecraft mit den eingebauten Shadern (Vibrant Visuals): modernes Licht, aber alles bleibt im Raster der Pixel. Nichts ist feiner als ein Pixel des Blocks, nichts ist verwaschen. Bei uns ist dieses Raster der Voxel mit 7,5 cm.

Daran lässt sich jede Kleinigkeit messen: **Liegt es im Raster der Voxel?**

| Was | Im Raster? |
|---|---|
| Farben | Ja |
| Wellen, Lichtlinien am Grund, Wolken, Sonne, Sterne | Ja |
| Schatten der Sonne | Ja, seit diesem Branch |
| Dunkle Ecken und Licht von anderen Flächen | Nein, weich über die Voxel hinweg |
| Spiegelungen, Nebel | Nein |

## Was stört

Größe: **S** ist eine kleine Änderung an einer Stelle, **M** betrifft mehrere Stellen, **L** braucht erst eine Entscheidung oder einen Versuch.

| Bereich | Was | Größe | Issue |
|---|---|---|---|
| Schatten | Nicht im Raster der Voxel | erledigt | |
| Schatten | Wolken werfen keine | M | [#6](https://github.com/prodbyeagle/voxelrender/issues/6) |
| Renderer | Dunkle Ecken sind nicht im Raster der Voxel | M | |
| Renderer | Ferne Bäume wirken beim Wechsel der Detailstufe durchsichtig | M | [#8](https://github.com/prodbyeagle/voxelrender/issues/8) |
| Renderer | Bild wird bei schneller Bewegung weich | L | [#5](https://github.com/prodbyeagle/voxelrender/issues/5) |
| Renderer | Einfaches Licht: Höhlen zu hell, Lava leuchtet nicht | M | [#9](https://github.com/prodbyeagle/voxelrender/issues/9) |
| Fenster | Bild steht, während man das Fenster zieht | M | [#10](https://github.com/prodbyeagle/voxelrender/issues/10) |
| Fenster | Mit VSync bei 240 Hz halbiert sich die Bildrate. Mit einer Grenze von 120 FPS kaum wichtig | S | [#7](https://github.com/prodbyeagle/voxelrender/issues/7) |
| Welt | Die Weltgenerierung überzeugt noch nicht | erledigt | |
| Bauen | Womit baut man, wenn ein Voxel 7,5 cm hat? | L | [#11](https://github.com/prodbyeagle/voxelrender/issues/11) |
| Oberfläche | Ist noch eine Debug-Oberfläche, keine fertige | erledigt | |

**Vorschlag für die Reihenfolge:** #6, dann dunkle Ecken im Raster, dann #8. Diese drei sieht man in jedem Bild. #5 und #7 zuletzt.

## Wie wir daran arbeiten

Die Liste wirkt größer, als sie ist. Manches ist schnell fertig, anderes frisst Stunden an Fehlersuche und endet nur in einem Benchmark. Deshalb:

- Ein Branch, eine Sache. Am Ende steht ein Bild vorher und nachher.
- Ist die Ursache nach dem ersten Versuch nicht klar, wird aufgeschrieben, was bekannt ist, und entschieden, ob es sich lohnt.
- Neue Ideen kommen in diese Datei und nicht in den laufenden Branch. Was als Nächstes drankommt, steht in [PLAN.md](../PLAN.md).
- Stört etwas, ohne dass klar ist, was: Screenshot machen (P) und hier mit einem Satz ablegen.

## Ideen

### Planeten statt einer endlosen Welt

Man fliegt in den Himmel, kommt irgendwann im Weltraum an und reist zu anderen Planeten.

**Dafür:** ein Ziel und ein Grund zum Erkunden. Jeder Planet könnte eigenes Licht, eigene Farben und Pflanzen haben, so wie heute die Biome.

**Dagegen:** Es braucht eine Geschichte, Raketen und einen Grund für die Reise. Das ist im Moment zu viel. Und die endlose Welt sieht gut aus und soll bleiben.

**Stand:** nicht geplant. Falls doch, gibt es einen kleineren Weg: Jeder Planet bleibt eine endlose, flache Welt mit eigenem Startwert und eigener Auswahl an Biomen. Der Weltraum wäre ein Übergang zwischen zwei Welten, der zugleich das Laden verdeckt. Runde Planeten bräuchten dagegen ein neues Raster für Voxel, Ringe und Schatten.
