# Artifact appendix

This is a workspace evidence guide for the revised working paper. Paths below are relative to the workspace root. The W01 source snapshot and all previous reports remain unchanged.

## Snapshot and data

- Source: work/W01-20261221/TOS-main/source/Alien-main
- Baseline inventory: outputs/research_agent/W01-20261221/BASELINE_SHA256.csv
- Claim boundaries: outputs/research_agent/W13-20261221/CLAIM_FREEZE.md
- D05 matrix audit: outputs/research_agent/W01-20261221/D05_AUDIT.csv
- D15 raw log index and statistics: outputs/research_agent/W06-20261221/D15_RUNS.csv and D15_SUMMARY.json in the same directory
- Diagnostic runs: outputs/research_agent/W07-20261221/W07_RUNS.csv and W07_SUMMARY.json in the same directory
- Fault and application logs: outputs/research_agent/W09-20261221 and W10-20261221
- External comparison limitations: outputs/research_agent/W08-20261221/W08_REPORT.md

## Offline verification

From the workspace root in PowerShell, run

    & ./outputs/research_agent/W13-20261221/audit_claims.ps1

The script checks 10 D15 and 20 W07 log hashes and the selected timing medians and D15 counters. It does not boot QEMU or regenerate experimental results.

## Experimental environment

The experiments use RISC-V QEMU with a durable-shadow device model. The W01 snapshot includes build tools under source/Alien-main/tools. W02–W11 contain isolated patches, scripts, environment records and serial logs for the corresponding experiments. Some images were removed after testing; retained hashes do not permit independent replay of those images.

The baseline scripts include tools/run_m33_crash_matrix.sh and tools/run_d15_phase_repeats.sh under the source directory. Re-running experiments requires the matching Rust toolchain, QEMU, build configuration and isolated writable images. Consult the per-work-item reports and scripts for the exact environment and fault setup. No fresh full reproduction was performed during W14.

## Release checklist

Confirm redistribution rights, remove private host paths from a public artifact, record tool versions and supply a stable archive with the exact source and test patches. Confirm upstream authorship and contribution attribution before submission.
