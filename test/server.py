import http.server,json,hashlib,sys
folder,ver=sys.argv[1:]
files={}
for n in ('update.json','update.json.sig'): files['/releases/latest/download/'+n]=open(f'{folder}/{n}','rb').read()
f=json.loads(files['/releases/latest/download/update.json'])['file']; files[f'/releases/download/v{ver}/{f}']=open(f'{folder}/{f}','rb').read()
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        print(s.path,flush=True); b=files.get(s.path)
        s.send_response(200 if b else 404); s.send_header('Content-Length',str(len(b or b''))); s.end_headers(); s.wfile.write(b or b'')
http.server.ThreadingHTTPServer(('127.0.0.1',8098),H).serve_forever()
