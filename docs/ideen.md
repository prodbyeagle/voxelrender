# Was noch stört, und Ideen

*Stand 28. Dezember 2026. Hier steht, was am Spiel noch nicht zufriedenstellt, und was daraus werden könnte. Was beschlossen und geplant ist, steht in [PLAN.md](../PLAN.md). Was schon gebaut ist, steht in [history.md](history.md).*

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
| Schatten der Sonne | Ja |
| Dunkle Ecken und Licht von anderen Flächen | Ja |
| Spiegelungen, Nebel | Nein |

## Was stört

Größe: **S** ist eine kleine Änderung an einer Stelle, **M** betrifft mehrere Stellen, **L** braucht erst eine Entscheidung oder einen Versuch.

| Bereich | Was | Größe | Issue |
|---|---|---|---|
| Schatten | Nicht im Raster der Voxel | erledigt | |
| Schatten | Wolken werfen keine | erledigt | [#6](https://github.com/prodbyeagle/voxelrender/issues/6) |
| Renderer | Dunkle Ecken sind nicht im Raster der Voxel | erledigt | |
| Renderer | Ferne Bäume wirken beim Wechsel der Detailstufe durchsichtig | erledigt | [#8](https://github.com/prodbyeagle/voxelrender/issues/8) |
| Renderer | Bild wird bei schneller Bewegung weich. MetalFX ist entfernt, unser TAA bleibt | entschieden | [#5](https://github.com/prodbyeagle/voxelrender/issues/5) |
| Renderer | Einfaches Licht: Lava beleuchtet nichts um sich herum. Dass Höhlen zu hell waren, ist erledigt | M | [#9](https://github.com/prodbyeagle/voxelrender/issues/9) |
| Fenster | Bild steht, während man das Fenster zieht | erledigt | [#10](https://github.com/prodbyeagle/voxelrender/issues/10) |
| Fenster | Mit VSync bei 240 Hz halbiert sich die Bildrate. Mit einer Grenze von 120 FPS kaum wichtig | S | [#7](https://github.com/prodbyeagle/voxelrender/issues/7) |
| Welt | Die Weltgenerierung überzeugt noch nicht | erledigt | |
| Bauen | Womit baut man, wenn ein Voxel 7,5 cm hat? | L | [#11](https://github.com/prodbyeagle/voxelrender/issues/11) |
| Oberfläche | Ist noch eine Debug-Oberfläche, keine fertige | erledigt | |

Offen sind davon noch das Bauen, das eine Entscheidung braucht, Lava im einfachen Licht und VSync bei 240 Hz.

## Wie wir daran arbeiten

Die Liste wirkt größer, als sie ist. Manches ist schnell fertig, anderes frisst Stunden an Fehlersuche und endet nur in einem Benchmark. Deshalb:

- Ein Branch, eine Sache. Am Ende steht ein Bild vorher und nachher.
- Ist die Ursache nach dem ersten Versuch nicht klar, wird aufgeschrieben, was bekannt ist, und entschieden, ob es sich lohnt.
- Neue Ideen kommen in diese Datei und nicht in den laufenden Branch. Was als Nächstes drankommt, steht in [PLAN.md](../PLAN.md).
- Stört etwas, ohne dass klar ist, was: Screenshot machen (P) und hier mit einem Satz ablegen.

## Ideen

### Das Spiel

*Entschieden am 27. Dezember 2026.* Ein Survival-Spiel in einer offenen, endlosen Welt. Jeder Seed ist eine eigene Welt. Es gibt keine Geschichte, keine Planeten und kein Raumschiff.

- **Licht ist das Thema.** Tagsüber erkunden und sammeln, nachts wird es dunkel, und man braucht Licht: Lagerfeuer, Laterne, Leuchtpilze, Kristalle. Das beleuchtete Zuhause ist der sichere Ort. Ein bisschen unheimlich, aber kein Horror.
- **Je weiter weg, desto seltsamer.** Rund um den Start ist normales Land, damit man die Welt erst einmal kennenlernt. Seltsame Biome sind selten, man muss sie suchen, zu Fuß und irgendwann vielleicht im Flug. Es gibt sie schon, siehe `weirdness` in `assets/biomes.cfg`.
- **Funde, die es nur dort gibt:** Erze und Materialien, die man noch nie gesehen hat und mitnehmen will. Das ist der Grund, auf die Jagd zu gehen.
- **Ausrüstung öffnet Biome.** Im Lavaland ist es zu heiß, um lange zu bleiben, man schmilzt. Eine Rüstung oder ein Anzug hilft, länger auszuhalten. Genauso bei Eis, und unter Wasser beim Atmen.
- **Leben:** Tiere und andere Einwohner. Dörfer, vielleicht kleine Städte.
- **Trampelpfade und Händler.** Ab und zu sieht man einen Pfad, und darauf Händler, die gerade irgendwohin unterwegs sind. Sie erscheinen nicht neben einem, man erwischt sie: hinlaufen, kurz reden, etwas kaufen.
- **Gold** ist die Währung. Man baut es in Minen ab, verdient es mit Arbeit für Dorfbewohner oder mit Aufgaben. Dafür werden die Höhlen wieder wichtig.
- **Aufgaben sind wohl die Hauptsache.** Es sollen sehr viele sein, zum Teil zufällig erzeugt, denn tausend von Hand sind keine Lösung.

**Offen:** Erzeugte Aufgaben fühlen sich mit der Zeit gleich an. Ein Weg könnte sein, sie aus dem zu machen, was in der Welt wirklich los ist: Dem Dorf fehlt Holz, weil kein Wald in der Nähe ist. Ein Händler ist nicht angekommen, und er liegt wirklich irgendwo auf seinem Pfad. Dann hat jede Aufgabe einen Grund, einen Ort und eine Folge.

### Planeten statt einer endlosen Welt

Am 26. und 27. Dezember 2026 ausprobiert und verworfen: Galaxien mit über hundert runden Planeten und einer Rakete. Es sah gut aus, nahm der Welt aber das Unendliche, und zusammen mit Survival wäre es ein Spiel über das Raumschiff geworden. Geblieben sind die fremden Biome und der Himmel.
