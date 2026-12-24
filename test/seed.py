import sqlite3,sys
c=sqlite3.connect(sys.argv[1]); c.execute("insert into games(title,status,rating,rank_in_score) values('Survivor','finished',9,0)"); c.commit()
