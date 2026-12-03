# Sign Windows release packages

Hanasu's **Signed Windows packages** workflow uses Azure Artifact Signing to sign the app before Inno Setup packages it, then signs the Setup EXE. It verifies both timestamped signatures before uploading the Windows packages and their SHA-256 checksums. The workflow is manually triggered from `main` and produces artifacts for review before a GitHub release.

## Set up the publisher once

1. Follow [Microsoft's Artifact Signing quickstart](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart) to create an account, complete publisher identity validation in Azure Portal, and create a **Public Trust** certificate profile. Check country eligibility before creating a paid resource. Individual eligibility is limited to the US and Canada; Microsoft lists eligible organization locations separately.
2. Create a Microsoft Entra app registration using [GitHub Actions OIDC with Azure](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/oidc-in-azure). Add a federated credential for GitHub environment `windows-signing` in `MantakaMahir/hanasu`. The issuer is `https://token.actions.githubusercontent.com`, the audience is `api://AzureADTokenExchange`, and the subject is `repo:MantakaMahir/hanasu:environment:windows-signing`. Assign the service principal **Artifact Signing Certificate Profile Signer** on the certificate profile. No client secret is required.
3. In the repository's **Settings → Environments → windows-signing**, restrict deployment branches to `main` and add these environment variables:

   | Variable | Value |
   | --- | --- |
   | `AZURE_CLIENT_ID` | Entra app registration's application (client) ID |
   | `AZURE_TENANT_ID` | Entra directory (tenant) ID |
   | `AZURE_SUBSCRIPTION_ID` | Subscription containing the signing profile |
   | `SIGNING_ENDPOINT` | Artifact Signing endpoint for the account's Azure region |
   | `SIGNING_ACCOUNT` | Artifact Signing account name |
   | `SIGNING_PROFILE` | Public Trust certificate profile name |

## Build a signed release

Set the next release version before running **Actions → Signed Windows packages → Run workflow** on `main`. Download `Hanasu-Windows-x64-signed` and use the two signed EXEs in the release. Generate the release-wide `SHA256SUMS.txt` and website update metadata from the final signed binaries and Linux packages. Signing changes the bytes, so do not reuse checksums from an unsigned build.

A valid Authenticode signature identifies the publisher. Microsoft SmartScreen can still show a reputation warning for new direct downloads. If the publisher is ineligible for Azure Public Trust, [SignPath Foundation](https://signpath.org/) is a separate signing option for approved open-source projects.
