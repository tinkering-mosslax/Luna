# Mail widget

This separate example package uses the Accounts build of Luna for Google and Microsoft
email. It owns the list, reader and composer: folders, search, sorting, answers, forwarding and files. Luna owns sign-in, per-account access,
provider requests, and confirmation of sends, Trash and saved files. The package contains no credentials,
sample accounts or real mail.

To package it, run `node examples/mail-widget/pack.cjs <path-to-Mail.lunawidget>`. Then
install that file from Luna's **+ → Install Widget File…** in a test profile that is
running an Accounts build. Installing does not connect an account. Open the bubble,
choose an account and pick which actions it may use. To change them later, use
**Widget Settings → Accounts**.

The current widget only uses email. For the API and limitations, see
[Accounts in widgets](../../ui/kinds/README.md#accounts-in-widgets). The browser fixture
in [accounts.js](../../tests/ui/accounts.js) runs the page against synthetic data; it
never signs in to a provider.
