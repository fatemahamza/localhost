#!/bin/bash

# Simple Server Testing Script
# Usage: ./test_server.sh

SERVER_IP="127.0.0.1"
SERVER_PORT="8080"
TEST_DURATION="2M"

echo "=== Starting Server Test ==="
echo "Testing: $SERVER_IP:$SERVER_PORT"
echo "Duration: $TEST_DURATION"
echo ""

# Find server process
SERVER_PID=$(lsof -t -i:$SERVER_PORT)
if [ -z "$SERVER_PID" ]; then
    echo "❌ No process found on port $SERVER_PORT"
    echo "Make sure your server is running!"
    exit 1
fi

# Clean up previous test logs
echo "Cleaning up previous test logs..."
rm -f memory_log.txt connection_log.txt

echo "Server process ID: $SERVER_PID"
echo ""

# Start memory monitoring in background
echo "Starting memory monitoring..."
(while true; do
    MEMORY=$(ps -o rss= -p $SERVER_PID 2>/dev/null)
    if [ ! -z "$MEMORY" ]; then
        echo "$(date '+%H:%M:%S'): ${MEMORY}KB" >> memory_log.txt
    fi
    sleep 5
done) &
MEMORY_MONITOR_PID=$!

# Start connection monitoring in background  
echo "Starting connection monitoring..."
(while true; do
    CONN_COUNT=$(netstat -an | grep :$SERVER_PORT | wc -l)
    echo "$(date '+%H:%M:%S'): $CONN_COUNT connections" >> connection_log.txt
    sleep 5
done) &
CONNECTION_MONITOR_PID=$!

echo "Running siege test for $TEST_DURATION..."
echo ""

# Run the siege test
siege -b -t$TEST_DURATION $SERVER_IP:$SERVER_PORT

# Stop background monitoring
kill $MEMORY_MONITOR_PID 2>/dev/null
kill $CONNECTION_MONITOR_PID 2>/dev/null

echo ""
echo "=== Test Results ==="

# Check final connection states
echo "Connection states:"
netstat -an | grep :$SERVER_PORT | awk '{print $6}' | sort | uniq -c

echo ""
echo "Memory usage log saved to: memory_log.txt"
echo "Connection log saved to: connection_log.txt"

# Simple pass/fail check
echo ""
echo "=== AUDIT CHECK ==="
echo "✅ Check siege output above for 'Availability: ≥ 99.5%'"
echo "✅ Check memory_log.txt - memory should not continuously grow"
echo "✅ Check connection states above - no excessive CLOSE_WAIT or hanging connections"

echo ""
echo "View logs:"
echo "cat memory_log.txt"
echo "cat connection_log.txt"