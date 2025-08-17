#!/usr/bin/env python3
import os
import sys

def main():
    # Print HTTP headers
    print("Content-Type: text/html")
    print()  # Empty line separates headers from body
    
    # Print HTML with your exact styling
    print("""<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>CGI Script - localhost</title>
    <style>
        body {
            font-family: 'Segoe UI', Tahoma, Geneva, Verdana, sans-serif;
            max-width: 900px;
            margin: 0 auto;
            padding: 20px;
            background: linear-gradient(135deg, #0E0C0A 0%, #1a1612 100%);
            color: #e8e8e8;
            min-height: 100vh;
        }

        .container {
            background: linear-gradient(145deg, rgba(224, 33, 138, 0.1), rgba(224, 33, 138, 0.05));
            padding: 30px;
            border-radius: 20px;
            backdrop-filter: blur(15px);
            border: 1px solid rgba(224, 33, 138, 0.3);
            box-shadow: 
                0 8px 32px rgba(224, 33, 138, 0.15),
                inset 0 1px 0 rgba(255, 255, 255, 0.1);
        }

        h1 {
            text-align: center;
            margin-bottom: 30px;
            font-size: 2.2em;
            font-weight: 700;
            background: linear-gradient(135deg, #e0218a, #ff4081);
            -webkit-background-clip: text;
            -webkit-text-fill-color: transparent;
            background-clip: text;
            text-shadow: 0 0 30px rgba(224, 33, 138, 0.3);
        }

        .test-grid {
            display: grid;
            grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
            gap: 25px;
            margin: 30px 0;
        }

        .test-card {
            background: linear-gradient(145deg, rgba(14, 12, 10, 0.8), rgba(14, 12, 10, 0.6));
            padding: 25px;
            border-radius: 15px;
            border: 2px solid transparent;
            background-clip: padding-box;
            position: relative;
            transition: all 0.3s cubic-bezier(0.4, 0, 0.2, 1);
        }

        .test-card::before {
            content: '';
            position: absolute;
            top: 0;
            left: 0;
            right: 0;
            bottom: 0;
            background: linear-gradient(135deg, #e0218a, #ff4081);
            border-radius: 15px;
            z-index: -1;
            padding: 2px;
            mask: linear-gradient(#fff 0 0) content-box, linear-gradient(#fff 0 0);
            mask-composite: subtract;
        }

        .test-card:hover {
            transform: translateY(-5px);
            box-shadow: 
                0 20px 40px rgba(224, 33, 138, 0.2),
                0 0 50px rgba(224, 33, 138, 0.1);
        }

        .test-card h3 {
            color: #e0218a;
            font-size: 1.1em;
            font-weight: 600;
            margin-bottom: 15px;
            text-shadow: 0 0 20px rgba(224, 33, 138, 0.3);
        }

        .cgi-info {
            color: #ffffff;
            margin: 10px 0;
            padding: 10px;
            background: rgba(255, 255, 255, 0.05);
            border-radius: 8px;
            border-left: 4px solid #e0218a;
        }

        .cgi-label {
            color: #e0218a;
            font-weight: 600;
            margin-right: 10px;
        }

        .cgi-value {
            font-family: 'Courier New', monospace;
            background: rgba(0, 0, 0, 0.3);
            padding: 5px 8px;
            border-radius: 4px;
            display: inline-block;
            margin-top: 5px;
        }

        .status-badge {
            background: linear-gradient(135deg, #4ade80, #22c55e);
            color: white;
            padding: 8px 16px;
            border-radius: 20px;
            font-weight: 600;
            text-align: center;
            margin: 20px 0;
            box-shadow: 0 4px 15px rgba(74, 222, 128, 0.3);
        }

        .server-info {
            font-size: 0.95em;
            color: #e0218a;
            margin-top: 30px;
            padding-top: 20px;
            border-top: 2px solid rgba(224, 33, 138, 0.3);
            font-weight: 500;
            text-align: center;
        }

        @keyframes pulse {
            0% { filter: drop-shadow(0 0 20px rgba(224, 33, 138, 0.3)); }
            100% { filter: drop-shadow(0 0 40px rgba(224, 33, 138, 0.6)); }
        }

        .pulse {
            animation: pulse 2s ease-in-out infinite alternate;
        }
    </style>
</head>
<body>
    <div class="container">
        <h1 class="pulse">🚀 Python CGI Active</h1>
        
        <div class="status-badge">
            ✅ CGI Script Successfully Executed
        </div>
        
        <div class="test-grid">""")
    
    # Request method card
    request_method = os.environ.get('REQUEST_METHOD', 'Unknown')
    print(f"""
            <div class="test-card">
                <h3>📡 Request Method</h3>
                <div class="cgi-info">
                    <span class="cgi-label">Method:</span>
                    <div class="cgi-value">{request_method}</div>
                </div>
            </div>""")
    
    # Server info card
    server_name = os.environ.get('SERVER_NAME', 'Unknown')
    server_port = os.environ.get('SERVER_PORT', 'Unknown')
    print(f"""
            <div class="test-card">
                <h3>🖥️ Server Information</h3>
                <div class="cgi-info">
                    <span class="cgi-label">Server:</span>
                    <div class="cgi-value">{server_name}:{server_port}</div>
                </div>
                <div class="cgi-info">
                    <span class="cgi-label">Protocol:</span>
                    <div class="cgi-value">{os.environ.get('SERVER_PROTOCOL', 'HTTP/1.1')}</div>
                </div>
            </div>""")
    
    # Path info card
    path_info = os.environ.get('PATH_INFO', '')
    script_name = os.environ.get('SCRIPT_NAME', '')
    print(f"""
            <div class="test-card">
                <h3>🛣️ Path Information</h3>
                <div class="cgi-info">
                    <span class="cgi-label">Script Name:</span>
                    <div class="cgi-value">{script_name if script_name else 'None'}</div>
                </div>
                <div class="cgi-info">
                    <span class="cgi-label">Path Info:</span>
                    <div class="cgi-value">{path_info if path_info else 'None'}</div>
                </div>
            </div>""")
    
    # Query string card
    query_string = os.environ.get('QUERY_STRING', '')
    print(f"""
            <div class="test-card">
                <h3>🔍 Query Parameters</h3>
                <div class="cgi-info">
                    <span class="cgi-label">Query String:</span>
                    <div class="cgi-value">{query_string if query_string else 'None'}</div>
                </div>
            </div>""")
    
    # POST data card if present
    content_length = int(os.environ.get('CONTENT_LENGTH', '0'))
    if content_length > 0:
        post_data = sys.stdin.read(content_length)
        print(f"""
            <div class="test-card">
                <h3>📤 POST Data</h3>
                <div class="cgi-info">
                    <span class="cgi-label">Content Length:</span>
                    <div class="cgi-value">{content_length} bytes</div>
                </div>
                <div class="cgi-info">
                    <span class="cgi-label">Data:</span>
                    <div class="cgi-value">{post_data}</div>
                </div>
            </div>""")
    
    # Environment card
    content_type = os.environ.get('CONTENT_TYPE', '')
    print(f"""
            <div class="test-card">
                <h3>🌐 Environment</h3>
                <div class="cgi-info">
                    <span class="cgi-label">Gateway Interface:</span>
                    <div class="cgi-value">{os.environ.get('GATEWAY_INTERFACE', 'CGI/1.1')}</div>
                </div>""")
    
    if content_type:
        print(f"""
                <div class="cgi-info">
                    <span class="cgi-label">Content Type:</span>
                    <div class="cgi-value">{content_type}</div>
                </div>""")
    
    print("""
            </div>
        </div>
        
        <div class="server-info">
            Powered by Python CGI | localhost HTTP Server
        </div>
    </div>
</body>
</html>""")

if __name__ == "__main__":
    main()