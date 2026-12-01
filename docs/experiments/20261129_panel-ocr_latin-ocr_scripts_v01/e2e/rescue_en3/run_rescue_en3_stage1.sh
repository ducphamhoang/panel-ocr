#!/bin/bash
# Rescue EN-3 stage 1: detection only on every page of scratchpad rescue3/in, arm A (aged-print, rescue 0.7) and arm B (shipped aged-print, 0.0). Resumable, batches of 10.
# usage: run_rescue_en3_stage1.sh <scratchpad> <onnx_binary> <repo>
SC=$1; BIN=$2; REPO=$3; R=$SC/rescue3; cd $REPO
B=$REPO/profiles/20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml
cp $B $R/profile_B.toml; sed 's/^confidence_rescue_threshold *= *0\.0/confidence_rescue_threshold  = 0.7/' $B > $R/profile_A.toml
n=$(diff $R/profile_B.toml $R/profile_A.toml | grep -c '^>'); [ "$n" = 1 ] || { echo "profile diff is not exactly one line ($n)"; exit 1; }
ls $R/in/*.jpg | xargs -n1 basename | sed 's/\.jpg$//' > $R/pages.txt
for arm in A B; do mkdir -p $R/s1_raw_$arm
  split -l 10 -d $R/pages.txt $R/s1batch_${arm}_
  for b in $R/s1batch_${arm}_*; do
    todo=0; for p in $(cat $b); do [ -f $R/s1_raw_$arm/${p}#raw.json ] || todo=1; done; [ $todo = 0 ] && continue
    d=$R/s1inb; rm -rf $d; mkdir -p $d; for p in $(cat $b); do cp $R/in/$p.jpg $d/; done
    rm -rf /root/.cache/panel-ocr/images
    env -u PC_CONF_GATE $BIN clean $d --profile-path $R/profile_$arm.toml --output-dir $R/s1_out_$arm --skip-inpaint --skip-denoise --keep-cache --hide-analytics > $R/s1_${arm}_$(basename $b).log 2>&1; echo "s1 $arm $(basename $b) rc=$? $(date -u +%H:%M:%S)" >> $R/progress.log
    for f in /root/.cache/panel-ocr/images/*#raw.json; do bn=$(basename "$f"); cp "$f" "$R/s1_raw_$arm/${bn#*_}"; done
    rm -rf /root/.cache/panel-ocr/images
  done; rm -f $R/s1batch_${arm}_*
done
echo S1DONE >> $R/progress.log
