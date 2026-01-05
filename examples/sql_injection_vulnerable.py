from flask import Flask, request
import sqlite3

app = Flask(__name__)

# 模拟数据库初始化
def init_db():
    conn = sqlite3.connect('example.db')
    cursor = conn.cursor()
    cursor.execute('CREATE TABLE IF NOT EXISTS users (id TEXT, name TEXT, secret_info TEXT)')
    cursor.execute("INSERT INTO users VALUES ('1', 'Alice', '这是私密数据 A')")
    cursor.execute("INSERT INTO users VALUES ('2', 'Bob', '这是私密数据 B')")
    conn.commit()
    conn.close()

@app.route('/api/user-profile')
def get_user_profile():
    # --- STEP 1: SOURCE (污染源头) ---
    # 外部不受信任的输入进入系统。
    # 攻击者输入: ?user_id=1' OR '1'='1
    tainted_input = request.args.get('user_id') 

    # --- STEP 2: PROPAGATION (污染传播) ---
    # 污点随着变量赋值和字符串拼接进行传播。
    # 即使经过了中间变量，只要没有进行“消减（Sanitization）”，它依然是带毒的。
    processed_id = tainted_input  # 模拟一些业务逻辑处理
    
    # 危险的操作：将污点直接拼接进 SQL 模板
    sql_query = "SELECT secret_info FROM users WHERE id = '" + processed_id + "'"
    
    # --- STEP 3: SINK (汇聚点/危险函数) ---
    # 这是最关键的一步。数据被传递给了能够执行指令的危险函数。
    # 此时生成的 SQL 为: SELECT secret_info FROM users WHERE id = '1' OR '1'='1'
    print(f"[DEBUG] 最终执行的 SQL: {sql_query}")
    
    try:
        conn = sqlite3.connect('example.db')
        cursor = conn.cursor()
        
        # 数据库驱动执行了被篡改的逻辑，导致全表数据泄露
        cursor.execute(sql_query) 
        results = cursor.fetchall()
        conn.close()
        
        return {"data": results}
    except Exception as e:
        return {"error": str(e)}, 500

if __name__ == '__main__':
    init_db()
    app.run(port=5000)