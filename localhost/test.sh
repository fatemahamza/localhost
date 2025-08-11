#!/bin/bash

# HTTP Server Error Code Test Suite
# Make sure your server is running on localhost:8080 before running these tests

echo "🧪 HTTP Server Error Code Test Suite"
echo "====================================="

# Test helper function
test_error() {
    local description="$1"
    local expected_code="$2"
    shift 2
    local curl_command="$@"
    
    echo ""
    echo "🔍 Testing: $description"
    echo "📝 Command: curl $curl_command"
    echo "🎯 Expected: HTTP $expected_code"
    
    # Run curl and capture both output and HTTP status
    response=$(curl -s -w "\nHTTP_STATUS:%{http_code}" "$@" 2>/dev/null)
    http_status=$(echo "$response" | grep "HTTP_STATUS:" | cut -d: -f2)
    content=$(echo "$response" | sed '/HTTP_STATUS:/d')
    
    echo "📊 Result: HTTP $http_status"
    
    if [ "$http_status" = "$expected_code" ]; then
        echo "✅ PASS"
    else
        echo "❌ FAIL - Expected $expected_code, got $http_status"
    fi
    
    # Show error page content if it's an error
    if [ "$http_status" -ge 400 ]; then
        echo "📄 Error page preview:"
        echo "$content" | head -3 | sed 's/^/   /'
    fi
}

# =============================================================================
# 400 Bad Request Tests
# =============================================================================

echo ""
echo "🔴 400 Bad Request Tests"
echo "------------------------"

# Test 1: Malformed HTTP request (using telnet-style raw request)
test_error "Malformed HTTP request line" 400 \
    --raw --data-raw $'INVALID REQUEST LINE\r\nHost: localhost\r\n\r\n' \
    -X POST http://localhost:8080/

# Test 2: Invalid HTTP version
test_error "Invalid HTTP version" 400 \
    -H "Connection: close" \
    --http0.9 http://localhost:8080/ || echo "   (Note: curl might not support HTTP/0.9)"

# Test 3: Missing Host header (HTTP/1.1 requires it)
test_error "Request with missing required headers" 400 \
    -H "Host:" \
    http://localhost:8080/

# =============================================================================
# 403 Forbidden Tests
# =============================================================================

echo ""
echo "🔴 403 Forbidden Tests"
echo "----------------------"

# Test 4: Directory traversal attempt
test_error "Directory traversal with ../" 403 \
    http://localhost:8080/..%2F..%2Fetc%2Fpasswd

# Test 5: More complex directory traversal
test_error "Complex directory traversal" 403 \
    http://localhost:8080/pages/../../../etc/hosts

# Test 6: URL encoded directory traversal
test_error "URL encoded directory traversal" 403 \
    http://localhost:8080/%2E%2E%2F%2E%2E%2Fetc%2Fpasswd

# Test 7: Mixed directory traversal in different methods
test_error "Directory traversal in DELETE" 403 \
    -X DELETE http://localhost:8080/../config.rs

test_error "Directory traversal in PUT" 403 \
    -X PUT -d "malicious content" http://localhost:8080/../../../etc/passwd

# =============================================================================
# 404 Not Found Tests
# =============================================================================

echo ""
echo "🔴 404 Not Found Tests"
echo "----------------------"

# Test 8: Non-existent file
test_error "Non-existent file" 404 \
    http://localhost:8080/nonexistent.html

# Test 9: Non-existent directory
test_error "Non-existent directory" 404 \
    http://localhost:8080/does/not/exist/

# Test 10: Non-existent API endpoint
test_error "Non-existent API endpoint" 404 \
    http://localhost:8080/api/nonexistent

# Test 11: OPTIONS on non-existent path
test_error "OPTIONS on non-existent path" 404 \
    -X OPTIONS http://localhost:8080/nonexistent

# Test 12: HEAD on non-existent file
test_error "HEAD on non-existent file" 404 \
    -I http://localhost:8080/missing.txt

# Test 13: DELETE non-existent file
test_error "DELETE non-existent file" 404 \
    -X DELETE http://localhost:8080/does-not-exist.txt

# =============================================================================
# 405 Method Not Allowed Tests
# =============================================================================

echo ""
echo "🔴 405 Method Not Allowed Tests"
echo "-------------------------------"

# Test 14: PATCH method (not supported)
test_error "Unsupported PATCH method" 405 \
    -X PATCH -d '{"test": "data"}' http://localhost:8080/

# Test 15: Custom invalid method
test_error "Custom invalid method" 405 \
    -X INVALID http://localhost:8080/

# Test 16: PUT on GET-only route
test_error "PUT on path that only allows GET" 405 \
    -X PUT -d "test data" http://localhost:8080/pages/

# Test 17: POST on path without POST route
test_error "POST on non-POST route" 405 \
    -X POST -d "test" http://localhost:8080/nonexistent-post-route

# =============================================================================
# 408 Request Timeout Tests
# =============================================================================

echo ""
echo "🔴 408 Request Timeout Tests"
echo "----------------------------"

# Test 18: Connection timeout (send partial request and wait)
echo "🔍 Testing: Connection timeout (partial request)"
echo "📝 Command: (echo -n 'GET / HTTP/1.1'; sleep 35) | nc localhost 8080"
echo "🎯 Expected: HTTP 408"
echo "⏳ This test takes ~35 seconds..."

timeout_result=$(timeout 40s bash -c '
    (echo -n "GET / HTTP/1.1\r\nHost: localhost\r\n"; sleep 35) | nc localhost 8080 2>/dev/null | head -1
')

if [[ "$timeout_result" == *"408"* ]]; then
    echo "✅ PASS - Timeout handled correctly"
else
    echo "❌ FAIL - Expected 408, got: $timeout_result"
fi

# Test 19: Slow header sending
echo ""
echo "🔍 Testing: Slow header timeout"
echo "📝 Sending headers slowly to trigger timeout"
echo "⏳ This test takes ~35 seconds..."

slow_timeout_result=$(timeout 40s bash -c '
    (
        echo -n "GET / HTTP/1.1\r\n"
        sleep 5
        echo -n "Host: localhost\r\n"
        sleep 30
        echo -n "\r\n"
    ) | nc localhost 8080 2>/dev/null | head -1
')

if [[ "$slow_timeout_result" == *"408"* ]]; then
    echo "✅ PASS - Slow request timeout handled"
else
    echo "❌ FAIL - Expected 408, got: $slow_timeout_result"
fi

# =============================================================================
# 413 Payload Too Large Tests
# =============================================================================

echo ""
echo "🔴 413 Payload Too Large Tests"
echo "------------------------------"

# Test 20: Large POST body (assuming 1MB default limit)
test_error "Large POST body (1.5MB)" 413 \
    -X POST \
    -H "Content-Type: application/octet-stream" \
    --data-binary @<(dd if=/dev/zero bs=1024 count=1536 2>/dev/null) \
    http://localhost:8080/upload

# Test 21: Large PUT body
test_error "Large PUT body (2MB)" 413 \
    -X PUT \
    -H "Content-Type: text/plain" \
    --data-binary @<(dd if=/dev/zero bs=1024 count=2048 2>/dev/null) \
    http://localhost:8080/test.txt

# Test 22: Large POST with Content-Length header
test_error "POST with large Content-Length header" 413 \
    -X POST \
    -H "Content-Length: 2097152" \
    -H "Content-Type: application/json" \
    --data-binary @<(dd if=/dev/zero bs=1024 count=2048 2>/dev/null) \
    http://localhost:8080/api

# =============================================================================
# 500 Internal Server Error Tests
# =============================================================================

echo ""
echo "🔴 500 Internal Server Error Tests"
echo "----------------------------------"

# Test 23: PUT to read-only filesystem (if applicable)
echo "🔍 Testing: PUT to potentially read-only location"
echo "📝 Command: curl -X PUT -d 'test' http://localhost:8080/readonly/test.txt"
echo "🎯 Expected: HTTP 500 (if filesystem is read-only)"

readonly_result=$(curl -s -w "%{http_code}" -X PUT -d "test data" http://localhost:8080/readonly/test.txt -o /dev/null 2>/dev/null)
echo "📊 Result: HTTP $readonly_result"

if [ "$readonly_result" = "500" ]; then
    echo "✅ PASS - Server error handled correctly"
elif [ "$readonly_result" = "200" ] || [ "$readonly_result" = "201" ]; then
    echo "ℹ️  INFO - No filesystem restrictions (file created successfully)"
else
    echo "❌ UNEXPECTED - Got HTTP $readonly_result"
fi

# Test 24: Upload to invalid directory
test_error "Upload to invalid/restricted directory" 500 \
    -X POST \
    -F "file=@/dev/null" \
    http://localhost:8080/upload/../../../invalid/location

# =============================================================================
# Additional Edge Cases
# =============================================================================

echo ""
echo "🔶 Additional Edge Case Tests"
echo "-----------------------------"

# Test 25: Very long URL
test_error "Very long URL (8KB)" 414 \
    http://localhost:8080/$(printf 'a%.0s' {1..8192})

# Test 26: Invalid characters in URL
test_error "Invalid characters in URL" 400 \
    "http://localhost:8080/test\x00\x01\x02"

# Test 27: Multiple Content-Length headers
test_error "Multiple Content-Length headers" 400 \
    -H "Content-Length: 10" \
    -H "Content-Length: 20" \
    -d "test data" \
    http://localhost:8080/

# =============================================================================
# Summary
# =============================================================================

echo ""
echo "🏁 Test Suite Complete!"
echo "======================="
echo ""
echo "📋 Summary of tested error codes:"
echo "   • 400 Bad Request - Malformed requests, invalid headers"
echo "   • 403 Forbidden - Directory traversal attempts"
echo "   • 404 Not Found - Missing files, invalid paths"
echo "   • 405 Method Not Allowed - Unsupported HTTP methods"
echo "   • 408 Request Timeout - Slow/incomplete requests"
echo "   • 413 Payload Too Large - Oversized request bodies"
echo "   • 500 Internal Server Error - Server-side failures"
echo ""
echo "💡 Tips:"
echo "   • Check your server logs for detailed error information"
echo "   • Verify your config.toml timeout and size limits"
echo "   • Ensure proper error page templates are in place"
echo "   • Test with different server configurations"
echo ""
echo "🔧 For custom testing, modify the curl commands above"
echo "   or create your own based on these patterns."