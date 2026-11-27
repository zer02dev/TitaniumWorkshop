---
id: 01JDA00000000000000000M002
type: plan
title: 'Doładowanie: turbo czy kompresor'
status: zaplanowane
project: e36
region: silnik
cost_estimate: 15000
time_estimate: miesiąc
variants:
  - name: Turbo GT2860RS
    cost: 9000
    pros: moc, potencjał
    cons: lag, więcej roboty
  - name: Kompresor
    cost: 13000
    pros: liniowa moc
    cons: drogi, mniejszy potencjał
chosen: Turbo GT2860RS
decision: '[[turbo-zamiast-kompresora]]'
steps:
  - title: Demontaż kolektora wydechowego
    task: '[[demontaz-kolektora]]'
  - title: Montaż turbo
    task: '[[montaz-turbo]]'
  - title: Strojenie na hamowni
---

Cel: 300 KM przy budżecie silnika 15 000 zł.
