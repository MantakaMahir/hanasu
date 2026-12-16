# Microsoft Store releases

`.github/workflows/store.yml` wraps the portable EXE from a GitHub release in an MSIX package. Publishing a release also submits the package to the Store. Microsoft then reviews it before it goes live.

To build the package without submitting it, run **Microsoft Store** from the Actions tab with a release tag and leave **publish** off. The MSIX is saved as a workflow artifact and can be uploaded by hand in Partner Center.

The workflow updates the package only. Change the description, screenshots, and "What's new" text in Partner Center.

## One-time setup

1. In Partner Center, open **Account settings → Tenants** and create or associate a Microsoft Entra ID tenant.
2. Open **User management → Microsoft Entra applications**, add an application, and give it the **Manager** role.
3. Create a key for the application.
4. Add these repository secrets on GitHub:
   - `STORE_TENANT_ID`
   - `STORE_CLIENT_ID`
   - `STORE_CLIENT_SECRET` (the key)
   - `STORE_SELLER_ID` (from **Account settings → Legal info**)

The key expires. When submissions start failing with a credentials error, create a new key and replace `STORE_CLIENT_SECRET`.
