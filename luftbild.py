# /// script
# dependencies = ["rasterio", "numpy", "truststore"]
# ///
"""DOP20 der Bayerischen Vermessungsverwaltung für Sunmap aufteilen."""
import shutil
import tempfile
import urllib.request
from pathlib import Path

import numpy as np
import rasterio
import truststore
from rasterio.enums import ColorInterp, Resampling

ZIEL = Path(__file__).resolve().parent / 'luftbild'
QUELLE = 'https://download1.bayernwolke.de/a/dop20/data/'


def export(ost, nord, ordner):
    name = f'32{ost}_{nord}.tif'
    pfad = ordner / name
    with urllib.request.urlopen(QUELLE + name, timeout=90) as antwort, pfad.open('wb') as datei:
        shutil.copyfileobj(antwort, datei)
    with rasterio.open(pfad) as bild:
        assert bild.crs.to_epsg() == 25832 and bild.shape == (5000, 5000)
        assert bild.transform.almost_equals(rasterio.transform.from_origin(ost*1000, (nord+1)*1000, .2, .2))
        assert bild.colorinterp[:3] == (ColorInterp.red, ColorInterp.green, ColorInterp.blue)
        for seite in (500, 50):
            rgb = bild.read((1, 2, 3), out_shape=(3, seite*10, seite*10), resampling=Resampling.average)
            assert rgb.dtype == np.uint8 and rgb.max() > rgb.min()
            rgba = np.full((seite, seite, 4), 255, dtype=np.uint8)
            for zeile in range(10):
                for spalte in range(10):
                    nummer = (ost-619)*10 + spalte + 30*((nord-5366)*10+9-zeile)
                    rgba[:, :, :3] = rgb[:, zeile*seite:(zeile+1)*seite, spalte*seite:(spalte+1)*seite].transpose(1, 2, 0)
                    rgba.tofile(ZIEL / f'{nummer}-{seite}.rgba')
    print(name, 'geprüft und aufgeteilt', flush=True)


if __name__ == '__main__':
    truststore.inject_into_ssl()
    ZIEL.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as temp:
        for ost in range(619, 622):
            for nord in range(5366, 5369):
                export(ost, nord, Path(temp))