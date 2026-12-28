"""Ensure a review survives Ask, stays off the wire, and goes away on deletion.
The provider is a loopback mock. Its requests stay in memory for this test.
"""
import sys, tempfile, threading, json, os, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from http.client import HTTPConnection
from pathlib import Path
from hidden_app import HiddenApp, check, run

def main():
    with tempfile.TemporaryDirectory(prefix='projection-verify-') as root:
        a = HiddenApp('review-projection', os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), os.path.join(root, 'app'), 'Ctrl+Alt+Shift+F13')
        a.env['COMMIT_BIRD_TEST_AUDIO'] = 'synthetic'
        events = []
        note = 'Local' + uuid.uuid4().hex[:12]
        person = 'Guest' + uuid.uuid4().hex[:10]

        class Inspect(BaseHTTPRequestHandler):

            def log_message(self, *args):
                pass

            def do_POST(self):
                body = self.rfile.read(int(self.headers['Content-Length']))
                events.append(body)
                conn = HTTPConnection('127.0.0.1', int(a.base.rsplit(':', 1)[1]), timeout=8)
                try:
                    conn.request('POST', self.path, body=body, headers={'Authorization': 'Bearer mock', 'Content-Type': 'application/json'})
                    resp = conn.getresponse()
                    data = resp.read()
                    self.send_response(resp.status)
                    self.send_header('Content-Type', resp.getheader('Content-Type'))
                    self.send_header('Content-Length', str(len(data)))
                    self.end_headers()
                    self.wfile.write(data)
                finally:
                    conn.close()

        def wait(title, pred):
            state = a.wait(pred, 16)
            check(title, bool(pred(state)))
            if not pred(state):
                raise RuntimeError((title, state['page'], a.notice(state)))

        def click(name):
            if not a.click(name):
                raise RuntimeError(name)
        try:
            with ThreadingHTTPServer(('127.0.0.1', 0), Inspect) as server:
                threading.Thread(target=server.serve_forever, daemon=True).start()
                a.env['COMMIT_BIRD_OPENAI_BASE_URL'] = f'http://127.0.0.1:{server.server_port}/v1'
                a.start()
                a.page('meeting')
                a.cmd('capture')
                wait('synthetic capture is running', lambda s: s['listening'])
                a.cmd('hear Run the staging checks if legal approves.')
                wait('confirmed text', lambda s: 'staging' in s['transcript'])
                click('reviewMeeting')
                click('reviewAdd')
                click('reviewName')
                a.type(person)
                click('reviewSavePerson')
                click('reviewPrivate')
                click('privateText')
                a.type(note)
                click('savePrivate')
                click('dialogCancel')
                click('dialogCancel')
                a.cmd('chat What did we agree to?')
                wait('assistant response', lambda s: bool(events) and (not s['busy']) and s['conversation'])
                check('asking before the speech worker has words preserves confirmation', 'staging' in a.state()['transcript'])
                start = len(events)
                a.cmd('end')
                wait('automatic title and recap', lambda s: len(events) > start and bool(s['meetings']) and s['meetings'][0]['hasNotes'])
                meeting, = Path(a.path('meetings')).glob('*.json')
                review = json.loads(meeting.read_text('utf8'))['review']
                check('name and note present in original review only', review['private_notes'] == note and review['people'][0]['name'] == person)
                before = len(events)
                a.cmd('create-tickets')
                wait('ticket proposal with mock agent', lambda s: len(events) > before and s['allTicketCount'] > 0)
                private = [note, person, review['turns'][0]['id']]
                check('all three request types contain the sample transcript', all((b'staging' in e.lower() for e in (events[0], events[start], events[before]))))
                check('no private text, roster or passage ID in any request', not any((secret.encode() in e for secret in private for e in events)))
                check('local tickets exclude private review material', not any((secret in t.read_text('utf8') for secret in private for t in Path(a.path('tickets')).glob('*.json'))))
                a.kill()
                a.start()
                a.page('history')
                click('meeting0')
                wait('the saved review reopens for deletion', lambda s: s['page'] == 'History' and 'meetingMore' in s['probes'])
                click('meetingMore')
                click('deleteMeeting')
                click('confirmAction')
                wait('delete clears history with tickets intact', lambda s: not s['meetings'] and (not meeting.exists()) and (s['allTicketCount'] > 0))
                total = len(events)
                a.kill()
                a.start()
                a.page('history')
                wait('restart after deletion sends nothing', lambda s: len(events) == total and (not s['meetings']) and (s['allTicketCount'] > 0))
                check('no note, roster or turn ID remains anywhere in the test profile', not any((secret in text for secret in private for text in a.everything().values())))
                server.shutdown()
        finally:
            a.close()
if __name__ == '__main__':
    run(main)
