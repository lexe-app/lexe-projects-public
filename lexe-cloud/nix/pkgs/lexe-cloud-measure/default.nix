# `lexe-cloud-measure <uki.efi>` predicts Azure CVM PCR values offline.
# The image manifest includes those predictions.
{ writers }:
writers.writePython3Bin "lexe-cloud-measure" { } (builtins.readFile ./lexe-cloud-measure.py)
