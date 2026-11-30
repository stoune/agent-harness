---
name: verify-iac
description: Validate Terraform/OpenTofu/Terragrunt formatting, linting, YAML hygiene, and Trivy security policies without mutating remote state.
---

# Skill: Verify IaC

## Execution Order

1. Format check: `terraform fmt -check -recursive`
2. Local schema validation (without touching remote state):
   - `terraform init -backend=false`
   - `terraform validate`
3. Static lints (if available in `PATH`):
   - `tflint --recursive`
   - `yamllint -s .`
4. Security policy scan (if `trivy` is available in `PATH`):
   - `trivy config --exit-code 1 .`
5. Never run `apply` or `destroy` during verification.
