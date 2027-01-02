# Luna's registrations

Google and Microsoft ask which app is signing in. The maintainer registers Luna once with each, and official builds include the result, so nobody else has to. Put these files here before building:

| File | What it is |
| --- | --- |
| `google.json` | The file Google offers when you create a client of the type **Desktop app**, unchanged |
| `microsoft.txt` | The Application (client) ID, on one line |

Git ignores both. A build without a file works, but doesn't offer that service on an ordinary launch. A file that can't be used fails the Rust tests.

## Isolated Google preview

Do not put a real registration in a worktree used by the local Chat builder. Its retained
review snapshot includes ignored files under `src-tauri/`. Build the preview without
registrations. From a **separate Windows PowerShell** launch, set `LUNA_ISOLATED_PROFILE`
and `WEBVIEW2_USER_DATA_FOLDER` to new test directories, and
`LUNA_TEST_GOOGLE_REGISTRATION` to the absolute path of the approved original Desktop app
JSON. Launch the preview from that shell. The Windows local-build app reads it directly
only with an explicitly isolated profile and no packaged Google registration. Luna
doesn't copy it into source, build output or logs; the override is not sent to agents.
OAuth grants or tokens created by the test belong only to the test profile. Do not put
the test account's password, tokens, or registration content in Chat.

This launch option is for maintainers. Users of an official build don't need any of
these steps, or their own registration.

They are not a way into anyone's account: signing in still needs the person. They can be read out of a published `Luna.exe`, which [Google expects of desktop apps](https://developers.google.com/identity/protocols/oauth2#installed). Someone could use them to pretend to be Luna, so don't publish them separately. Replacing a Google client signs out everyone who signed in with the old one once you delete it.

## Google

Choose **External**, not **Personal**, for a Luna registration that anyone besides the creator must use. Google returns `client_user_mismatch` when another account tries a Personal-mode client. A Personal project cannot be converted to External: use a separate project, not just a new client in the old project. See [Google's setup guide](https://support.google.com/cloud/answer/15544987).

1. In [Google Cloud](https://console.cloud.google.com/apis/library/gmail.googleapis.com), choose or make an External project for Luna and enable the **Gmail API**, the [**Google Calendar API**](https://console.cloud.google.com/apis/library/calendar-json.googleapis.com) and the [**Google Tasks API**](https://console.cloud.google.com/apis/library/tasks.googleapis.com).
2. Under [Branding](https://console.cloud.google.com/auth/branding), name the app and give a support address.
3. Under [Audience](https://console.cloud.google.com/auth/audience), choose **External**, then **Publish app**, so the status is **In production**. For a project in **Testing**, Google applies its seven-day refresh-token expiry to Gmail access. The identity-only exception does not cover Gmail, Calendar or Tasks permissions.
4. Under [Data Access](https://console.cloud.google.com/auth/scopes), add `openid`, `userinfo.email`, `gmail.metadata`, `gmail.readonly`, `gmail.send`, `gmail.modify`, `calendar.events.owned.readonly`, `calendar.events.owned`, `calendar.calendarlist.readonly`, `tasks.readonly` and `tasks`. Luna asks each person only for what they turn on. The Testing refresh-token exception applies only to identity scopes.
5. Under [Clients](https://console.cloud.google.com/auth/clients), create a **Desktop app** client and download its file.

Until Google has [verified](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) Luna, people see a warning that the app isn't verified, and at most 100 people can connect over the project's lifetime.

## Microsoft

1. In [App registrations](https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade), choose **New registration**, with accounts in any organization and personal Microsoft accounts.
2. For the redirect, choose **Public client/native** and enter `http://localhost`.
3. Under **API permissions**, add the delegated Microsoft Graph rights `Mail.ReadBasic`, `Mail.Read`, `Mail.Send` and `Mail.ReadWrite`.
4. Copy the **Application (client) ID**.

Many organizations don't let their people connect an app without a [verified publisher](https://learn.microsoft.com/entra/identity-platform/publisher-verification-overview).
