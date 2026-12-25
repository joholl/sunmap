# Sunmap

Wann liegt die Terrasse im Schatten? Wie lange bekommt das Dach im Winter direkte Sonne? Mit **Sunmap** erkundest du Orte in Bayern in 3D und siehst, wie Gebäude, Gelände und Bäume den Lichteinfall verändern.

Sunmap läuft im Browser. Du brauchst keine Installation und kein Konto, aber einen Browser mit [WebGPU](https://developer.mozilla.org/de/docs/Web/API/WebGPU_API) und aktivierter Hardwarebeschleunigung.

## Schnellstart

1. Verschiebe die Karte zu deinem Ziel und zoome hinein, bis das Kilometerraster erscheint. Mit **Luftbild** findest du einzelne Gebäude leichter.
2. Klicke auf das Haus oder Grundstück, das du untersuchen möchtest. Dieser Punkt wird die Mitte der 3D-Ansicht. Ein Klick auf das Downloadsymbol wählt stattdessen die Kachelmitte.
3. Wähle bei Bedarf weitere Kacheln aus. Gelb markiert deine Auswahl, Grün bereits gespeicherte Gebiete. Ein erneuter Klick hebt die Auswahl auf.
4. Prüfe die angezeigte Datenmenge und klicke auf **Herunterladen**. Ein Klick oder Tipp auf den **grünen Würfel** öffnet eine gespeicherte Kachel sofort in 3D.
5. Wähle **Sonnenstand** und verschiebe die Regler für Datum und Uhrzeit. Du kannst den Zeitpunkt auch direkt in der Jahreskarte auswählen.

> **Tipp:** Beginne mit einer Kachel. Sie umfasst 1 km² und kann mehrere hundert MB groß sein. Über das Downloadsymbol in der 3D-Ansicht kannst du später Nachbarkacheln ergänzen, ohne die Kameraposition zu verlieren.

## Steuerung

| Aktion | Bedienung |
| --- | --- |
| Ansicht drehen und neigen | Linke Maustaste gedrückt halten und ziehen |
| Karte verschieben | Rechte oder mittlere Maustaste gedrückt halten und ziehen |
| Zoomen | Mausrad |
| Fläche untersuchen | Mauszeiger über die Punkte bewegen |
| Maßstäbliche Draufsicht | **Nord** |
| Alle gespeicherten Gebiete anzeigen | **Gesamt** |
| Anderen Ort wählen | **2D-Karte** |

## Ansicht wählen

**Modus und Farbe sind unabhängig.** Der Modus bestimmt, was Sunmap berechnet. Die Farbe bestimmt, wie du das Ergebnis siehst.

| Modus | Anzeige |
| --- | --- |
| **Karte** | 3D-Punktwolke ohne Sonnenberechnung |
| **Sonnenstand** | Sonne und Schatten zu einem bestimmten Zeitpunkt |
| **Sonnenrechner** | Sonnenstunden oder Sonnenenergie über einen Zeitraum |

Mit **Farbig** erkennst du das Gelände anhand des Luftbilds. **Höhe** färbt die Punkte nach ihrer Höhe über Normalhöhennull (NHN). Die Skala passt sich dem Bildausschnitt an. **Sonne** zeigt die Analysefarben ohne Überlagerung und in der Kartenansicht einen einheitlichen warmen Farbton.

## Beispiel: Abendsonne im Garten

1. Richte die Kamera auf den Garten und wähle **Sonnenrechner**. Über **Ausschnitt übernehmen** legst du das Analysegebiet neu fest. Gedämpfte Bereiche liegen außerhalb der Berechnung.
2. Stelle den Zeitraum etwa auf **1. Mai bis 30. September** und die Ortszeit auf **17:00 bis 21:00**. Für einen einzelnen Tag wählst du dasselbe Start- und Enddatum.
3. Wähle **Sonnenstunden**. Nach Abschluss der Berechnung zeigt das Fadenkreuz den Mittelwert für eine Fläche von **2 × 2 m**. Vergleiche so zum Beispiel zwei mögliche Sitzplätze.

Du kannst während der Berechnung zoomen, drehen und die Farbe wechseln. Das Analysegebiet bleibt dabei fest. Auch der Wechsel zwischen **Sonnenstunden** und **Sonnenenergie** startet die Berechnung nicht neu.

## Ergebnisse einordnen

- **Sonnenstunden** geben an, wie lange direkte Sonne geometrisch möglich ist. Bewölkung ist nicht berücksichtigt.
- **Sonnenenergie** ist eine Schätzung der direkten Einstrahlung auf eine horizontale Fläche bei klarem Himmel, in kWh/m². Sie ist **keine Prognose für den Ertrag einer Photovoltaikanlage**. Dachneigung, diffuse Strahlung und Reflexionen sind nicht eingerechnet.
- Die Berechnung verwendet **2026** und die Ortszeit in Bayern einschließlich Sommerzeit. Hindernisse außerhalb des Analysegebiets werfen keinen berechneten Schatten. Das ist besonders bei tief stehender Sonne wichtig.
- Die Laserdaten stammen aus Befliegungen. Fassaden und Flächen unter Baumkronen können Lücken aufweisen. Im Luftbild sind außerdem die Schatten vom Aufnahmezeitpunkt sichtbar. Wähle **Sonne**, um nur die berechneten Schatten zu beurteilen.

## Häufige Fragen

### Wo werden die Daten gespeichert?

Sunmap lädt die ausgewählten Laserdaten und Luftbilder von der Bayerischen Vermessungsverwaltung und verarbeitet sie auf deinem Gerät. Die aufbereiteten Daten bleiben im lokalen Speicher deines Browserprofils. Beim Löschen der Websitedaten oder bei Platzmangel können sie verloren gehen.

### Warum sehe ich schwarze Flächen?

In 3D sind nur gespeicherte Gebiete sichtbar. Prüfe die Abdeckung auf der **2D-Karte**. Bei kleinen Lücken kannst du unter **Darstellung** die Punktgröße erhöhen. Sind Klassen ausgeblendet, wähle **Alle Klassen anzeigen**.

### Was hilft, wenn die Darstellung ruckelt?

Unter **Darstellung → Qualität** stehen drei Optionen zur Wahl:

- **Auto** (Standard) passt die Punktdichte beim Bewegen an die gemessenen Bildzeiten an. Auf Mobilgeräten ist die Einstellung sparsamer. Sobald die Kamera stillsteht, verfeinert sich das Bild wieder.
- **Manuell** hält den gewählten Qualitätsfaktor beim Bewegen und im Stand konstant. Ein kleinerer Wert entlastet die Grafikkarte.
- **Original** zeigt alle Originalpunkte im Ausschnitt ohne Ausdünnung. Große Gebiete benötigen dabei viel Speicher.

Die Qualität beeinflusst nur die Darstellung. Die Sonnenberechnung verwendet immer die vollständigen Punkte im Analysegebiet. Für schnellere Berechnungen kannst du die Zahl der Detailkacheln verringern. Dadurch wird auch das Analysegebiet kleiner.

## Datenquellen

- [Laserscan](https://geodaten.bayern.de/opengeodata/OpenDataDetail.html?pn=laserdaten) und [Orthophotos (DOP20)](https://www.ldbv.bayern.de/produkte/luftbilder/orthophotos.html): © Bayerische Vermessungsverwaltung, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Die Daten werden zugeschnitten, aufbereitet und in 3D dargestellt.
- Straßenkarte: © [OpenStreetMap-Mitwirkende](https://www.openstreetmap.org/copyright)