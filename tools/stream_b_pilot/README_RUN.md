# Stream B fine-tune pilot - how to run (research only, NOT for release)

What this is: fine-tunes the AOT-GAN generator (MIT weights, `inpainting.ckpt`) on synthetic lettering pasted over text-free webtoon tiles.
The tiles come from a dataset whose artwork is copyrighted by third parties (the dataset card's CC BY-NC covers only its annotations).
Keep the package private; do not publish the tiles or the resulting checkpoint; the checkpoint is for the blind test only.

## Kaggle (free GPU) - steps
1. kaggle.com -> Create -> New Notebook. Right panel: Accelerator = GPU (T4 or P100), Internet = On (needed once to download VGG19 weights).
2. Upload this zip as a private Dataset (Add Input -> Upload), or drag it into the notebook's input.
3. Open `kaggle_notebook.ipynb` from the zip (File -> Import Notebook), or paste its 3 cells into a new notebook.
4. Run all cells. Expected: about 45-90 minutes for 8000 iterations; a checkpoint is saved every 500 iterations to `/kaggle/working/ckpt`.
5. If the session stops early, re-run: it resumes from `ckpt/last.pt`.
6. Download `ckpt/G_8000.ckpt` (or the newest `G_*.ckpt`) and `train_log.txt`, and hand them back to Claude.

## Colab - same, using a GPU runtime; upload the zip to the Colab files panel, unzip, run the same commands.

## What to send back
`G_<iters>.ckpt` (about 23 MB) and `train_log.txt`. Do not send any token or password.
