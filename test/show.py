import sqlite3,sys,os
for p in sys.argv[1:]: print(os.path.basename(p), sqlite3.connect(p).execute('select title,rating from games').fetchall())
