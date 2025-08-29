#!/bin/bash

# HTTP Error Code Test Suite
# Tests all required error codes: 400, 403, 404, 405, 413, 500

SERVER_URL="http://localhost:8080"
PASSED=0
FAILED=0
TOTAL=0

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

echo -e "${BLUE}🧪 HTTP Error Code Test Suite${NC}"
echo "========================================"
echo "Testing server at: $SERVER_URL"
echo ""

# Function to test HTTP status code
test_status_code() {
    local test_name="$1"
    local expected_code="$2"
    local test_command="$3"
    local description="$4"
    
    echo -e "${YELLOW}🔍 Testing: $test_name${NC}"
    echo "📝 Command: $test_command"
    echo "🎯 Expected: HTTP $expected_code"
    
    # Execute the command and capture the status code
    local actual_code
    if [[ "$test_command" == *"nc localhost"* ]]; then
        # Special handling for netcat commands
        actual_code=$(eval "$test_command" 2>/dev/null | head -1 | grep -o 'HTTP/[0-9.]\+ [0-9]\+' | awk '{print $2}')
    else
        # Regular curl commands
        actual_code=$(eval "$test_command" -s -o /dev/null -w "%{http_code}" 2>/dev/null)
    fi
    
    echo "📊 Result: HTTP $actual_code"
    
    if [ "$actual_code" = "$expected_code" ]; then
        echo -e "✅ ${GREEN}PASS${NC}"
        ((PASSED++))
    else
        echo -e "❌ ${RED}FAIL - Expected $expected_code, got $actual_code${NC}"
        ((FAILED++))
    fi
    
    ((TOTAL++))
    echo ""
}

echo -e "${RED}🔴 400 Bad Request Tests${NC}"
echo "------------------------"

test_status_code \
    "Malformed HTTP request line" \
    "400" \
    "echo -e 'INVALID REQUEST LINE\r\nHost: localhost\r\n\r\n' | nc localhost 8080" \
    "Invalid request format should return 400"

test_status_code \
    "Invalid HTTP version" \
    "400" \
    "echo -e 'GET / HTTP/0.9\r\nHost: localhost\r\n\r\n' | nc localhost 8080" \
    "HTTP/0.9 version should return 400"

test_status_code \
    "Missing Host header" \
    "400" \
    "echo -e 'GET / HTTP/1.1\r\nConnection: close\r\n\r\n' | nc localhost 8080" \
    "Missing Host header should return 400"

test_status_code \
    "Malformed header" \
    "400" \
    "echo -e 'GET / HTTP/1.1\r\nHost: localhost\r\nBadHeader\r\n\r\n' | nc localhost 8080" \
    "Header without colon should return 400"

echo -e "${RED}🔴 403 Forbidden Tests${NC}"
echo "----------------------"

test_status_code \
    "URL encoded directory traversal" \
    "403" \
    "curl '$SERVER_URL/..%2F..%2Fetc%2Fpasswd'" \
    "URL encoded traversal should be blocked"

test_status_code \
    "Double URL encoded traversal" \
    "403" \
    "curl '$SERVER_URL/%2E%2E%2F%2E%2E%2Fetc%2Fpasswd'" \
    "Double encoded traversal should be blocked"

echo -e "${RED}🔴 404 Not Found Tests${NC}"
echo "----------------------"

test_status_code \
    "Non-existent file" \
    "404" \
    "curl '$SERVER_URL/nonexistent.html'" \
    "Missing file should return 404"

test_status_code \
    "Non-existent directory" \
    "404" \
    "curl '$SERVER_URL/does/not/exist/'" \
    "Missing directory should return 404"

test_status_code \
    "Non-existent API endpoint" \
    "404" \
    "curl '$SERVER_URL/api/nonexistent'" \
    "Missing API endpoint should return 404"

test_status_code \
    "PUT to non-existent route" \
    "404" \
    "curl -X PUT -d 'test data' '$SERVER_URL/newfile.txt'" \
    "PUT to unmapped route should return 404"

echo -e "${RED}🔴 405 Method Not Allowed Tests${NC}"
echo "-------------------------------"

test_status_code \
    "PATCH method (unsupported)" \
    "405" \
    "curl -X PATCH -d '{\"test\": \"data\"}' '$SERVER_URL/'" \
    "PATCH method should return 405"

# Note: These might still return 400 if method validation is in parser
echo -e "${YELLOW}⚠️  Note: Some 405 tests might return 400 if method validation is in HTTP parser${NC}"

echo -e "${RED}🔴 413 Payload Too Large Tests${NC}"
echo "------------------------------"

echo "📦 Creating test files..."
# Create 2MB file (larger than 1MB limit)
dd if=/dev/zero of=large_file.bin bs=1M count=2 2>/dev/null

test_status_code \
    "Large POST body (2MB)" \
    "413" \
    "curl -X POST --data-binary @large_file.bin '$SERVER_URL/upload'" \
    "Large file upload should return 413"

test_status_code \
    "Large Content-Length header" \
    "413" \
    "curl -X POST -H 'Content-Length: 2097152' -d 'small data' '$SERVER_URL/'" \
    "Oversized Content-Length should return 413"

echo "🧹 Cleaning up test files..."
rm -f large_file.bin

echo -e "${RED}🔴 500 Internal Server Error Tests${NC}"
echo "----------------------------------"

echo "Creating broken CGI script..."
mkdir -p ./cgi-bin
cat > ./cgi-bin/broken.py << 'EOF'
#!/usr/bin/python3
import sys
print("Content-Type: text/html")
print()
sys.exit(1)  # Force script failure
EOF
chmod +x ./cgi-bin/broken.py

test_status_code \
    "Broken CGI script execution" \
    "500" \
    "curl -H 'Host: localhost' '$SERVER_URL/cgi-bin/broken.py'" \
    "Failed CGI script should return 500"

echo "Cleaning up test files..."
rm -f ./cgi-bin/broken.py

echo "========================================"
echo -e "${BLUE}📊 Test Results Summary${NC}"
echo "========================================"
echo -e "Total tests: $TOTAL"
echo -e "${GREEN}Passed: $PASSED${NC}"
echo -e "${RED}Failed: $FAILED${NC}"

if [ $FAILED -eq 0 ]; then
    echo -e "${GREEN}🎉 All tests passed! Your HTTP error handling is working correctly.${NC}"
    exit 0
else
    echo -e "${RED}⚠️  Some tests failed. Check the output above for details.${NC}"
    exit 1
fi