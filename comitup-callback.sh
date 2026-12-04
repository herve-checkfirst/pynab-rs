#!/usr/bin/env bash

if [ "$1" == "CONNECTED" ]; then
	# Météo et qualité de l'air : nabz relit ses réglages (tous ses services).
	systemctl is-active --quiet nabz && sudo systemctl kill --signal=SIGUSR1 --kill-who=main nabz
	systemctl is-enabled --quiet nabblockly && sudo systemctl start nabblockly
	echo '{"type":"command","sequence":[{"choreography":"nabd/vert.chor"}]}' | nc -4 -w 5 -v localhost 10543
elif [ "$1" == "HOTSPOT" ]; then
	systemctl is-enabled --quiet nabblockly && sudo systemctl stop nabblockly
	echo '{"type":"command","sequence":[{"choreography":"nabd/rouge.chor"}]}' | nc -4 -w 5 -v localhost 10543
elif [ "$1" == "CONNECTING" ]; then
	echo '{"type":"command","sequence":[{"choreography":"nabd/orange.chor"}]}' | nc -4 -w 5 -v localhost 10543
fi
