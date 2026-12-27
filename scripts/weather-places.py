"""Convert the 2026 Census National Places Gazetteer ZIP to the bundled lookup.
https://www2.census.gov/geo/docs/maps-data/data/gazetteer/2026_Gazetteer/2026_Gaz_place_national.zip
Run from the project root with the downloaded archive as the sole argument.
"""
import hashlib
import re
import sys
from pathlib import Path
from zipfile import ZipFile

archive = Path(sys.argv[1])
if hashlib.sha256(archive.read_bytes()).hexdigest() != "af678e2d990827c89ee39b98c82de6e90b693c7361ff0e559ae3076670dd2863":
    sys.exit("Unexpected Census archive")
with ZipFile(archive) as data:
    rows = data.read(data.namelist()[0]).decode("utf-8").splitlines()
places = []
for row in rows[1:]:
    state, _, _, _, name, *_, lat, lon = row.split("|")
    name = re.sub(r" \(balance\)$", "", name)
    name = re.sub(r" (CDP|city|town|village|borough|comunidad|zona urbana|municipality|corporation)$", "", name)
    if name.startswith(("Nashville-Davidson ", "Lexington-Fayette ", "Augusta-Richmond ", "Athens-Clarke ", "Macon-Bibb ")):
        name = name.split("-")[0]
    if name == "Louisville/Jefferson County metro government":
        name = "Louisville"
    if name == "Urban Honolulu":
        name = "Honolulu"
    places.append(f"{name.lower()}|{state.lower()}|{float(lat):.4f}|{float(lon):.4f}\n")
Path("src-rust/src/weather-places.txt").write_text("".join(sorted(places)), encoding="utf-8")
