# `lexe-cloud-measure <uki.efi>`: the Azure CVM PCRs a UKI will produce,
# predicted offline. The image's manifest is built with it.
{ writers }:
writers.writePython3Bin "lexe-cloud-measure" { } (builtins.readFile ./lexe-cloud-measure.py)
