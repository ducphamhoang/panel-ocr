#!/bin/bash
# Rescue end-to-end study, step 1: clean every frozen page with arm A (shipped profile) and arm B (same file, rescue line set to 0.0). Resumable, batches of 5.
# usage: run_rescue_e2e.sh <scratchpad> <onnx_binary> <repo>
SC=$1; BIN=$2; REPO=$3; G=$SC/gate; R=$SC/rescue_e2e; mkdir -p $R; cd $REPO
FZ=$REPO/docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/e2e/rescue_e2e/rescue_e2e_frozen_v01.json
for st in manga_recommended other_aged_print; do
  src=$(python3 -I -c "import json;print(json.load(open('$FZ'))['profiles']['$st'])")
  cp $REPO/$src $R/${st}_A.toml; sed 's/^confidence_rescue_threshold *= *0\.7/confidence_rescue_threshold  = 0.0/' $R/${st}_A.toml > $R/${st}_B.toml
  n=$(diff $R/${st}_A.toml $R/${st}_B.toml | grep -c '^>'); [ "$n" = 1 ] || { echo "profile diff is not exactly one line for $st ($n)"; exit 1; }
  python3 -I -c "import json;print('\n'.join(json.load(open('$FZ'))['pages']['$st']))" > $R/pages_$st.txt
done
for arm in A B; do mkdir -p $R/out_$arm $R/raw_$arm $R/res_$arm
  for st in manga_recommended other_aged_print; do
    split -l 5 -d $R/pages_$st.txt $R/batch_${arm}_${st}_
    for b in $R/batch_${arm}_${st}_*; do
      todo=0; for p in $(cat $b); do [ -f $R/res_$arm/$p.json ] || todo=1; done; [ $todo = 0 ] && continue
      d=$R/inb; rm -rf $d; mkdir -p $d; for p in $(cat $b); do cp $G/in/$p.jpg $d/; done
      rm -rf /root/.cache/panel-ocr/images
      env -u PC_CONF_GATE $BIN clean $d --profile-path $R/${st}_$arm.toml --output-dir $R/out_$arm --keep-cache --hide-analytics > $R/${arm}_$(basename $b).log 2>&1; echo "$arm $(basename $b) rc=$? $(date -u +%H:%M:%S)" >> $R/progress.log
      for f in /root/.cache/panel-ocr/images/*#raw.json; do bn=$(basename "$f"); cp "$f" "$R/raw_$arm/${bn#*_}"; done
      for p in $(cat $b); do [ -f $R/out_$arm/${p}_clean.jpg ] && $BIN residual-check $R/out_$arm/${p}_clean.jpg --format json > $R/res_$arm/$p.json 2>/dev/null; done
      rm -rf /root/.cache/panel-ocr/images
    done; rm -f $R/batch_${arm}_${st}_*
  done
done
echo ALLDONE >> $R/progress.log
