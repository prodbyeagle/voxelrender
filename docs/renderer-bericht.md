# Renderer-Bericht

## Ergebnis des Umbaus (20.12.2026)

**Ziel erreicht: scharf, exakt und 120 Hz bei 1440p.** Links vorher (PR #12), rechts nachher, beides in Bewegung mit TAA:

![Kanten](renderer-bericht/neu-kanten.png)

![Schatten](renderer-bericht/neu-schatten.png)

| | vorher (PR #12) | jetzt |
|---|---|---|
| Pixel, die sicher stimmen | 1 von 16 | alle |
| Auflösung der Schatten | 640×360, weichgezeichnet | 2560×1440 |
| Kleinste Pflanzen-Voxel | 2,5 cm | 1,25 cm |
| Nähe zum Idealbild, in Bewegung (mehr ist besser) | 23,6 dB | 30,3 dB |
| Sprint im Wald, GPU | 6,8 ms | 6,3 ms |
| Stehen im Wald, GPU | 7,5 ms | 6,7 ms |

**Im Vollbild:** 5 Minuten Dauersprint im Schnitt 6,8 ms (146 FPS), langsamstes Prozent 9,5 ms, kein Frame über 16,4 ms. Mit Limit 120 kam im Zauberwald jeder Frame pünktlich, im Wald 99,3 %.

**Was neu ist**

- Blöcke und Pflanzen werden als Rechtecke gezeichnet. Verdecktes wird vorher aussortiert.
- Sonnenlicht hat volle Auflösung und klebt in 2,5-cm-Feldern an den Flächen. Was darüber bekannt ist, wird in der Welt gespeichert, nicht am Bildschirm. Deshalb stehen Schatten still, solange die Sonne still steht.
- Raten, verrauschte Übergänge und das Strahlenraster sind weg. Das TAA ist neu eingestellt.
- `brick-bench` schlägt fehl, wenn eine Ansicht über 7,2 ms liegt, und misst auch in Bewegung.
- Das FPS-Limit hält seinen Takt. Vorher wurden aus 120 teils nur 111.
- Die automatische Auflösung ist entfernt.

**Was es kostet:** rund 0,9 GB mehr Speicher (3,4 statt 2,5 GB). Indirektes Licht ist weiter grob aufgelöst und weichgezeichnet, weil es weich sein soll. TAA macht Kanten immer noch etwas weicher als „Kantenglättung aus“.

Alles ab hier ist der ursprüngliche Bericht von vor dem Umbau.

---

Stand 20.12.2026, Apple M5, 2560×1440, deine Einstellungen (100 %, TAA, Path Tracing).

## 1. Kurz gesagt

- **Dein Gefühl stimmt.** Auch bei „100 %“ ist das Bild zum großen Teil zusammengeschätzt.
- **240 Hz sind mit diesem Renderer nicht erreichbar.** Ziel: 4,2 ms. Gemessen in Bewegung: etwa 8 bis 11 ms. Auch bei 50 % Auflösung noch 5 bis 6 ms.
- **Nicht alles ist schlecht gebaut.** Welt, Nachladen, Sound und App können bleiben. Das Problem sitzt in `brick-render`.
- **Ein Neubau mit demselben Strahlverfahren würde scheitern.** Allein die Frage „welcher Block ist hier?“ kostet pro Pixel ehrlich gerechnet 12 ms (ohne Pflanzen 6 bis 7 ms).

## 2. Warum es pixelig und unscharf ist

Jedes Bild zeigt dreimal dieselbe Stelle, vergrößert:

| links | Mitte | rechts |
|---|---|---|
| so wie jetzt | jeder Pixel bekommt seinen eigenen Strahl | alles pro Pixel, auch das Licht, ohne TAA |

### Gepunktete, ausgefranste Kanten

![Kanten](renderer-bericht/kanten.png)

Bei 1440p wird nur **jeder 4. Pixel in jede Richtung** richtig nachgeschaut, also 1 von 16 (`lib.rs:199-200`).

```
■ · · · ■ · · · ■      ■ = echter Strahl
· · · · · · · · ·      · = wird aus den Nachbarn abgeleitet oder geraten
· · · · · · · · ·
· · · · · · · · ·
■ · · · ■ · · · ■
```

- Liegen die Nachbarn auf derselben Fläche, wird die Antwort berechnet. Das ist genau.
- Sonst wird in Bewegung bei 3 von 4 solchen Pixeln einfach der Nachbar **kopiert** (`trace.metal:106-112`). Das sind die Punkte und Treppen.
- Sehen alle vier Nachbarn Himmel, wird Himmel gemalt, ohne nachzuschauen (`trace.metal:102-103`). Dünne Äste oder Halme dazwischen **verschwinden**. Der Kommentar im Code sagt es selbst: Details dünner als zwei Rasterschritte (bis 8 Pixel) können durchrutschen.

### Matschige Schatten

![Schatten](renderer-bericht/schatten.png)

Licht und Schatten werden bei **640×360** berechnet, auf deinem 2560×1440-Monitor. Danach werden sie zweimal weichgezeichnet (`denoise.metal`) und hochgezogen. Deshalb sind Schattenkanten Wolken statt Kanten.

### Weiche Ferne

![Ferne](renderer-bericht/ferne.png)

- **TAA weichzeichnet auch bei 100 %.** Jeder Pixel mischt immer seine 8 Nachbarn mit ein (`upscale.metal:112-113`) und dazu bis zu 16 alte Frames.
- **Ferne Blöcke sind nur etwa 1,7 Pixel groß**, und jeder hat eine eigene zufällige Helligkeit von ±18 % (`common.metal:141`). Das flimmert, und TAA muss es wegschmieren.
- **Der Übergang zwischen Detailstufen ist absichtlich verrauscht** (`trace.metal:5-9`). Ohne TAA sieht man das als Punkte (rechtes Bild, ferne Stämme).

### Klobige Pflanzen

Die Modelle sind mit 1,25 cm gezeichnet, gezeigt werden höchstens 2,5 cm (`plants.metal:12`).

## 3. Wohin die Zeit geht

Wiese, in Bewegung, pro Schritt gemessen (ms):

```
Ziel 240 Hz            ████████▍                      4,2

Welcher Block? (2 ×)   ███████▋                       3,8
Licht und Glätten      ███▌                           1,8
Farbe zusammensetzen   ██▌                            1,3
TAA                    ██▏                            1,1
Bloom, Endbild         ▊                              0,4
                       ───────────────────────────
Summe                  ████████████████▊              8,4
```

Selbst **ohne jedes Licht** wären Blocksuche, Zusammensetzen und TAA zusammen schon 6,2 ms.

## 4. Was die Abkürzungen sparen

GPU-Zeit in ms (Mittel aus zwei Median-Läufen, abwechselnd gemessen):

| Variante | Wiese | Wald |
|---|---|---|
| wie jetzt | 7,7 | 8,8 |
| nicht mehr raten | 10,6 | 11,8 |
| nicht raten, Licht in halber Auflösung | 13,5 | 15,9 |
| jeder Pixel ein eigener Strahl | 17,8 | 19,2 |
| alles pro Pixel, mit TAA | 27,5 | 33,2 |
| alles pro Pixel, ohne TAA | 26,4 | 32,0 |
| wie jetzt, ohne Pflanzen | 5,7 | 7,0 |
| wie jetzt, Licht „Einfach“ | 6,7 | 7,5 |

- **Scharf und schnell zugleich geht hier nicht.** Scharf kostet 3- bis 4-mal so viel.
- **Pflanzen kosten rund 2 ms.** Geplant waren 0,5 ms.
- **Path Tracing ist nicht der Hauptschuldige.** „Einfach“ spart nur etwa 1 bis 1,3 ms.

### Weniger Auflösung

| Auflösung | 100 % | 87,5 % | 75 % | 62,5 % | 50 % |
|---|---|---|---|---|---|
| Wiese | 9,8 | 8,7 | 7,3 | 6,9 | 5,2 |
| Wald | 10,8 | 9,8 | 8,2 | 7,8 | 6,0 |

Ein Viertel der Pixel kostet noch gut die Hälfte der Zeit. Diese Messreihe lief zu einer anderen Zeit als die Tabelle darüber; der GPU-Takt schwankt, deshalb nur innerhalb einer Tabelle vergleichen.

## 5. Warum „Performance zuerst“ nicht gehalten hat

1. **Die Regel vergleicht nur mit dem letzten Stand** (höchstens 3 % langsamer), nicht mit 4,2 ms. Es gibt keine feste Obergrenze.
2. **Das Ziel wurde bei 60 % Auflösung gesetzt** („6 ms am Boden“). Danach wurde 100 % zum Standard, mit laut `PLAN.md` 8 bis 10 ms.
3. **Budgets waren nicht bindend.** Pflanzen: 0,5 ms geplant, 2,9 ms laut `PLAN.md`, trotzdem drin.
4. **Der Benchmark misst fast nur eine ruhende Kamera.** Dann wird nicht geraten. Nur die Ansicht „flight“ bewegt sich.

## 6. Neu bauen?

### Bleibt

`brick-world` (Blöcke, Ringe), `brick-gen` (Gelände, Nachladen), `brick-plants` (Modelle), `brick-gpu` und `brick-sys` (müssen für Dreiecke erweitert werden), `brick-ui`, `brick-audio`, `brick-app`, `brick-core`.

### Neu

`brick-render`: rund 4.100 Zeilen, davon gut die Hälfte Shader.

### Vermeidbar oder nicht

| Problem                                                      | Im Neubau        | Wie                                                               |
| ------------------------------------------------------------ | ---------------- | ----------------------------------------------------------------- |
| Geratene Pixel, verschwindende Äste                          | vermeidbar       | jeder Pixel wird exakt bestimmt                                   |
| Matschige Schatten                                           | vermeidbar       | Licht **pro Blockfläche** statt pro Pixel (noch nicht erprobt)    |
| Unschärfe durch TAA                                          | vermeidbar       | kein TAA als Pflicht                                              |
| Flimmern durch ferne Zufallsfarben                           | weitgehend       | Zufallshelligkeit mit der Entfernung ausblenden (geht auch heute) |
| Klobige Pflanzen, 2 ms Kosten                                | vermutlich       | Pflanzen als Dreiecke, nur in der Nähe                            |
| Flimmern bei Dingen kleiner als ein Pixel                    | **unvermeidbar** | entweder es flimmert etwas oder es wird weich                     |
| Schöne weiche Schatten und echtes indirektes Licht kostenlos | **unvermeidbar** | Licht kostet Zeit; es wird geteilt und gespeichert                |
|                                                              |                  |                                                                   |

### Zu „Voxel sind schwerer als Minecraft“

Minecraft ist auch eine Voxel-Welt, zeichnet aber die sichtbaren Würfelseiten als Dreiecke. Der Unterschied ist die Größe: Minecraft-Blöcke sind 1 m, unsere 7,5 cm. Auf dieselbe Fläche kommen etwa 180-mal so viele Seiten. Darum wurde mit Strahlen gearbeitet. Ob Dreiecke bei uns schnell genug sind, **weiß noch niemand**. Gemessen ist das nicht, und winzige ferne Dreiecke sind für die GPU ungünstig.

## 7. Vorschlag

1. **Du legst das Ziel fest.** Mein Vorschlag: native Auflösung, kein Raten, kein Pflicht-TAA, mindestens 120 Hz (8,3 ms), 240 Hz als Wunsch.
2. **Ein kleiner Versuch vor dem Neubau.** Nur die Blocksuche, zweimal: (a) Dreiecke in der Nähe, (b) Strahlen mit einem sicheren Vorlauf in grober Auflösung („beam optimization“). Hürde: höchstens 2 ms im Wald ohne Pflanzen bei 1440p.
3. **Nur wenn einer die Hürde nimmt**, wird `brick-render` neu gebaut, neben dem alten, bis es besser ist.
4. **Feste Obergrenze in `scripts/check.sh` oder `brick-bench`**, in Bewegung gemessen. Was darüber liegt, wird nicht committet.

Nimmt keiner die Hürde, ist 240 Hz mit 7,5-cm-Blöcken auf diesem Chip zu teuer. Dann heißt die Wahl: 120 Hz oder größere Blöcke.

## 8. Wo ich vorher falsch lag

- **Automatische Auflösung:** Sie hätte bei dir dauerhaft auf 50 % gestanden und das Ziel trotzdem verfehlt. Sie steht jetzt standardmäßig auf **aus**. Außerdem kann sie zwischen zwei Stufen pendeln und ruckelt bei jedem Wechsel. Ich empfehle, sie zu entfernen.
- **„Kosten fallen etwa mit der Pixelzahl“:** stimmt nicht, siehe Tabelle in Abschnitt 4.
- **„Dreiecke wären der größte Gewinn“:** eine Vermutung, nicht gemessen.

## 9. Grundlage und Grenzen

**Komplett gelesen:** alle Shader in `brick-render` und `ui.metal`, alle Quelldateien von `brick-render`, `brick-gpu/src/lib.rs`, `brick-plants`, in `brick-world` alles außer `lib.rs`, `brick-gen/src/stream.rs`, `brick-app/src/main.rs` und `window.rs`, `brick-ui/src/painter.rs`, `brick-bench`, `oracle.rs`.

**Nicht gelesen:** Geländeerzeugung (Gelände, Bäume, Biome, Rauschen), Sound, übrige Menüs und Textsatz, `brick-sys`, `brick-core`.

**Messung:** ohne Fenster (`--screenshot --fly 3`, 150 Frames), du hast den Mac nebenbei benutzt. Einzelschritte mit `--profile`. CPU-Zeit und Ruckler habe ich nicht untersucht. Die Vergleichsvarianten wurden in einer Kopie gebaut, dein Code blieb dafür unverändert.
