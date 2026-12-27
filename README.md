# GPX Eval

Statistics and maps for hikes, road rides and mountain bike rides, from GPX files. Written in Rust, nothing to install.

The app speaks English, Spanish, German, French, Polish and Norwegian. Its texts were translated by an AI model, so corrections from native speakers are welcome.

## Start

Get it from the [releases page](https://github.com/btx-007/GPX-Eval/releases):

- **`gpx-eval-…-setup.exe`** installs it for your Windows user, without admin rights. It adds a Start menu entry and, if you like, an entry under “Open with” for GPX files. Your present default program for GPX files stays as it is.
- **`gpx-eval-…-windows-x64.zip`** runs without installation: unpack it anywhere.

The programs are not signed, so Windows may ask for confirmation the first time. On Linux and macOS, build it yourself as described below; those builds are less tested.

Start **GPX Eval** and drop your GPX files or folders into the window. Without installation, double-click `gpx-eval.exe`; it also loads every GPX file from its own folder and the folders below.

The window is drawn by Edge or Chrome, but everything is computed on your computer. `--browser` uses your default browser instead.

## What you get

- **Activity detection** for hiking, running, cycling and mountain biking, with the reasons and a confidence. If it is wrong, pick the right one from the list; the choice is remembered for that file.
- **Map** with a topographic default (OpenTopoMap: OpenStreetMap data with contour lines). Also CyclOSM, OpenStreetMap, satellite, and the IGN maps and aerial photos of Spain. Extra contour lines, shading, 3D and signposted routes can be switched on over any of them.
- **Profile** linked to the map. Drag across it to get the numbers for a section. Colour by gradient, speed, elevation, heart rate or surface.
- **Statistics**: moving time and stops, ascent and descent, splits, climbs with category and climbing rate, descents, gradient distribution, fastest stretches, energy, estimated bike power, difficulty, daylight. For hikes the standard walking time (DIN 33466), for mountain bikes downhill distance and longest descent.
- **Ground**: surface, kind of way, hiking and singletrail difficulty from OpenStreetMap, on request.
- **Settings** (the button next to the title): your weight, bike and backpack weight, metric or US units (metric is the default), language (that of the system by default), maximum heart rate, smoothing, light or dark. They are remembered.
- **Replay**, export as a web page, JSON or CSV, print.

## Command line

```
gpx-eval-cli --text ride.gpx                     report in the terminal
gpx-eval-cli --html ride.html ride.gpx           page with map and charts to pass on
gpx-eval-cli --csv all.csv C:\Tracks             one line per activity
gpx-eval-cli --json - ride.gpx                   every number
gpx-eval-cli --activity mtb --smoothing high ride.gpx
gpx-eval-cli --text --units us --weight 165lb ride.gpx
gpx-eval-cli --text --lang de ride.gpx
gpx-eval-cli --help                              everything else
```

`gpx-eval-cli.exe` is the same program for the terminal. `gpx-eval.exe` opens without a console window. Use the first for scripts, because the terminal does not wait for the second.

Put `--html`, `--csv` and `--json` before their output file; all other names are input files or folders.

## How the numbers are made

- **Moving or standing** is decided from the straight-line speed over 20 seconds, so position jitter during a break adds neither time nor distance.
- **Ascent** uses the elevation smoothed along the track and ignores swings below 3 m (`--smoothing`, `--ele-threshold`). Other programs smooth differently, so differences of 5 to 10 % are normal.
- **Top speed** is the fastest 10 seconds, which keeps GPS spikes out.
- **Energy and power** are estimates without wind. Enter your weights in the settings.
- **Road or mountain bike** is judged by speed on the flat and downhill, gradients, and turning. A quiet ride on forest roads can look like a road ride. The Ground lookup settles most of these.

## What goes over the internet

Map images are loaded for the area you look at, so the map providers can see that area. The Ground lookup sends the course of the route to `overpass-api.de`, and only when you press the button. Nothing else leaves the computer.

An exported web page contains the full track. If it starts at your home, so does the page.

Settings and Ground results are stored in `%APPDATA%\gpx-eval`.

## Build

With Rust 1.82 or newer:

```
cargo build --release
cargo test
```

`src/track.rs` cleans the data, `analysis.rs` computes the statistics, `classify.rs` detects the activity, `surface.rs` matches OpenStreetMap, `server.rs` and `ui/` are the app. `main.rs` and `bin/gpx-eval-cli.rs` only start it, without and with a console.

GitHub builds the installer and the zip for every change (`.github/workflows/build.yml`). To publish a new version, raise the version in `Cargo.toml` and, under `name = "gpx-eval"`, in `Cargo.lock`, then choose Actions, Build, Run workflow and tick “Publish”. The installer script is `installer/gpx-eval.nsi`, for [NSIS](https://nsis.sourceforge.io).

## Translations

Each language is one file in `ui/lang`. The English text is the key, `{0}` marks a value that is filled in. `cargo test` checks that every language has every text. A new language also needs an entry in `src/i18n.rs` and in the settings list in `ui/index.html`.

CSV column names, the help text of the command line and numbers in CSV and JSON stay English in every language, so that scripts keep working.

## Licence

Apache License 2.0, see [LICENSE](LICENSE). Bundled parts keep their own licences: MapLibre GL JS and maplibre-contour (BSD 3-Clause), the Overpass font (SIL OFL 1.1) and the Rust libraries. See [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) and `ui/vendor`.

Maps and terrain come from OpenStreetMap contributors, OpenTopoMap, CyclOSM, Waymarked Trails, Esri, the Instituto Geográfico Nacional and the AWS terrain tiles, each under its own terms. Please keep the use of these free services modest.
