import { moving, serveEngine } from '../shared/engineServe';
import { emailReader } from './emailReader';
import init from './engine/email.js';

/** Uses the headers, the parts and the pictures of a message once. */
const FIRST_MAIL = `From: "A" <a@example.com>
To: =?utf-8?Q?=C3=A9?= <b@example.com>
Subject: =?utf-8?B?w6k=?=
Date: Fri, 11 Dec 2026 16:30:00 +0000
Content-Type: multipart/related; boundary=a

--a
Content-Type: text/html; charset=iso-8859-1
Content-Transfer-Encoding: quoted-printable

<p>=E9<img src=3D"cid:p"></p>
--a
Content-Type: image/png
Content-ID: <p>
Content-Transfer-Encoding: base64

iVBORw0KGgo=
--a--
`;

serveEngine({
  load: (wasmUrl) => init({ module_or_path: wasmUrl }),
  methods: {
    ...emailReader,
    attachment(file: number, number: number, index: number) {
      const data = emailReader.attachment(file, number, index);
      return moving(data, [data.buffer]);
    },
  },
  warmUp(run) {
    const file = -1 - run; // the page's numbers start at 1
    emailReader.open(file, new TextEncoder().encode(FIRST_MAIL).buffer as ArrayBuffer);
    emailReader.close(file);
  },
});
