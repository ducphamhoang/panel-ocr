#!/bin/bash
# Rescue EN-3 stage 2, step 1: clean every page of scratchpad rescue3/s2/in with arm A (aged-print, rescue 0.7) and arm B (shipped aged-print, 0.0). Resumable, batches of 5.
# usage: run_rescue_en2.sh <scratchpad> <onnx_binary> <repo>
SC=$1; BIN=$2; REPO=$3; R=$SC/rescue3/s2; cd $REPO
B=$REPO/profiles/20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml
cp $B $R/profile_B.toml; sed 's/^confidence_rescue_threshold *= *0\.0/confidence_rescue_threshold  = 0.7/' $B > $R/profile_A.toml
n=$(diff $R/profile_B.toml $R/profile_A.toml | grep -c '^>'); [ "$n" = 1 ] || { echo "profile diff is not exactly one line ($n)"; exit 1; }
ls $R/in/*.jpg | xargs -n1 basename | sed 's/\.jpg$//' > $R/pages.txt
for arm in A B; do mkdir -p $R/out_$arm $R/raw_$arm $R/res_$arm
  split -l 5 -d $R/pages.txt $R/batch_${arm}_
  for b in $R/batch_${arm}_*; do
    todo=0; for p in $(cat $b); do [ -f $R/res_$arm/$p.json ] || todo=1; done; [ $todo = 0 ] && continue
    d=$R/inb; rm -rf $d; mkdir -p $d; for p in $(cat $b); do cp $R/in/$p.jpg $d/; done
    rm -rf /root/.cache/panel-ocr/images
    env -u PC_CONF_GATE $BIN clean $d --profile-path $R/profile_$arm.toml --output-dir $R/out_$arm --keep-cache --hide-analytics > $R/${arm}_$(basename $b).log 2>&1; echo "$arm $(basename $b) rc=$? $(date -u +%H:%M:%S)" >> $R/progress.log
    for f in /root/.cache/panel-ocr/images/*#raw.json; do bn=$(basename "$f"); cp "$f" "$R/raw_$arm/${bn#*_}"; done
    for p in $(cat $b); do [ -f $R/out_$arm/${p}_clean.jpg ] && $BIN residual-check $R/out_$arm/${p}_clean.jpg --format json > $R/res_$arm/$p.json 2>/dev/null; done
    rm -rf /root/.cache/panel-ocr/images
  done; rm -f $R/batch_${arm}_*
done
echo ALLDONE >> $R/progress.log
