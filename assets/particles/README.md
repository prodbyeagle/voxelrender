# Partikel

Jede Datei ist ein Effekt mit ihrem Namen. Am einfachsten geht es mit dem **Editor**: `cargo run --release -- --editor`, oder im Spiel im Debug-Menü auf der Seite „Welt“. Er zeigt jede Änderung sofort und schreibt diese Dateien. Kommentare am Anfang einer Datei bleiben dabei erhalten, alle anderen nicht.

Von Hand geht es auch: ändern und speichern, das laufende Spiel übernimmt es sofort. Eine neue Datei findet es beim nächsten Start.

Ansehen kann man alles auf dem Testgelände: `cargo run --release -- --stage`, oder nur einen Effekt mit `--effect campfire`. Im Spiel: Debug-Menü, Seite „Welt“, „Testgelände“.

Ein Effekt besteht aus Ebenen, jede beginnt mit ihrem Namen in Klammern. Bei vielen Zahlen dürfen zwei stehen, wie `life = 0.3 0.8`. Dann bekommt jedes Teilchen etwas dazwischen.

| Woher und wann | |
|---|---|
| `from` | `air` füllt die Luft um die Kamera, wie Schnee. Alle anderen brauchen eine Quelle: `ball` (Kugel oder Punkt), `line` (Linie, wie eine Klinge), `box`, `ring` |
| `reach` | Radius der Quelle, oder ihre halbe Länge, in m |
| `per_second`, `per_meter` | wie viele pro Sekunde, und für jeden Meter, den die Quelle sich bewegt |
| `at_once` | wie viele auf einmal, wenn es losgeht |
| `amount` | nur in der Luft: wie viele, 1 = 131.000 in jedem von fünf Kästen um die Kamera |

| Bewegung | |
|---|---|
| `speed` | Tempo weg von der Quelle, in m/s. Unter 0 fliegen sie hinein |
| `spread` | 0 = alle entlang der Achse der Quelle, 1 = in alle Richtungen |
| `take_along` | wie viel vom Tempo der Quelle sie mitnehmen, 0 bis 1 |
| `gravity` | wie stark sie fallen, in m/s². Unter 0 steigen sie |
| `drag` | wie stark die Luft sie bremst. Ohne `drag` wirkt auch kein Wind |
| `wind` | wie viel vom Wind sie annehmen, 0 bis 1 |
| `swirl` | wie stark die Luft sie herumwirbelt |
| `fall`, `sway` | nur in der Luft: Falltempo in m/s, und wie weit sie zur Seite schwanken, in m |
| `on_contact` | was am Boden und an Wänden passiert: `pass` (hindurch), `vanish` (weg), `bounce` (prallt ab), `stay` (bleibt liegen) |
| `bounce` | wie viel Schwung beim Abprallen bleibt, 0 bis 1 |

| Aussehen | |
|---|---|
| `life` | wie lange sie leben, in Sekunden |
| `then` | die Ebene, zu der sie danach werden. Sie muss weiter unten stehen |
| `width`, `height` | Breite in cm, und wie viel mal so hoch. Kleine sind häufiger als große |
| `color` | eine oder mehrere Farben, jedes Teilchen hat eine davon. Namen aus `materials.cfg`, Farben wie `#ff8040`, oder `source` für das, woraus die Quelle ist |
| `fade` | statt `color`: Farben, die ein Teilchen nacheinander hat |
| `size` | bis zu 8 Zahlen: wie groß sie im Lauf ihres Lebens sind, 1 = normal |
| `glow`, `shine` | wie stark sie leuchten, und bis zu 8 Zahlen dafür, wie sich das zusammen mit `fade` ändert |
| `even` | wie sehr Licht durch sie hindurchgeht. Bei 0 haben sie helle und dunkle Seiten wie Steine |
| `smooth` | 1 = bewegt sich frei, 0 = in Schritten von 1,25 cm |
| `nearest` | näher an der Kamera gibt es keine, in m |
| `grow` | nur in der Luft: wie viel größer sie in der Ferne sind, 0 bis 1 |
