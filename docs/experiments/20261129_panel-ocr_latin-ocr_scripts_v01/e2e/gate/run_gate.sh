#!/bin/bash
# Gate measurement, step 1: detection-only runs G0 (env unset) and G1 (PC_CONF_GATE=0.7), resumable, batches of 10 pages.
# usage: run_gate.sh <scratchpad> <experiment_binary> <recommended_profile.toml>
SC=$1; BIN=$2; PROF=$3; G=$SC/gate; mkdir -p $G; cd /home/user/panel-ocr
run_arm() { arm=$1; envs=$2; rawdir=$G/raw_$arm; mkdir -p $rawdir
  ls $G/in/*.jpg | xargs -n1 basename | sed 's/.jpg//' > $G/pages_$arm.txt; rm -f $G/batch_${arm}_*; split -l 10 -d $G/pages_$arm.txt $G/batch_${arm}_
  for b in $G/batch_${arm}_*; do
    todo=0; for p in $(cat $b); do [ -f $rawdir/${p}#raw.json ] || todo=1; done; [ $todo = 0 ] && continue
    d=$G/inb_$arm; rm -rf $d; mkdir -p $d; for p in $(cat $b); do cp $G/in/$p.jpg $d/; done
    rm -rf /root/.cache/panel-ocr/images
    env -u PC_CONF_GATE -u PC_OWNER_FIX -u PC_BUBBLE_LOCK -u PC_WRITE_CHECK -u PC_SCALED_CROP $envs $BIN clean $d --profile-path $PROF --output-dir $G/out_$arm --skip-inpaint --skip-denoise --keep-cache --hide-analytics > $G/${arm}_$(basename $b).log 2>&1
    for f in /root/.cache/panel-ocr/images/*#raw.json; do bn=$(basename "$f"); cp "$f" "$rawdir/${bn#*_}"; done
    echo "$arm $(basename $b) rc=$? $(date -u +%H:%M:%S)" >> $G/progress.log
  done; }
run_arm g0 "PC_DUMMY=1"
echo "G0 DONE" >> $G/progress.log
run_arm g1 "PC_CONF_GATE=0.7"
echo ALLDONE >> $G/progress.log
