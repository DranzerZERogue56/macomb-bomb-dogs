// Pretend visitors (design §20). Each one looks at a page, waits 1-3 seconds
// like a person reading, and looks at another; most watch the live game.
//   VUS=100 DURATION=45s
import http from 'k6/http';
import { check, sleep } from 'k6';
import { Counter } from 'k6/metrics';

const base = __ENV.BASE_URL || 'http://lb:8088';
const game = '01999999-0000-7000-8000-000000000001';
const cached = new Counter('from_cache');

export const options = {
	scenarios: {
		visitors: {
			executor: 'ramping-vus',
			stages: [
				{ duration: __ENV.RAMP || '10s', target: Number(__ENV.VUS || 10) },
				{ duration: __ENV.DURATION || '45s', target: Number(__ENV.VUS || 10) }
			],
			gracefulRampDown: '5s'
		}
	},
	// The run fails if more than 1 in 100 requests fail or most are slow.
	thresholds: { http_req_failed: ['rate<0.01'], http_req_duration: ['p(95)<500'] },
	summaryTrendStats: ['avg', 'med', 'p(95)', 'p(99)', 'max']
};

// [share out of 100, path]
const pages = [
	[40, `/api/v1/games/${game}`],
	[20, `/api/v1/games/${game}/plays`],
	[10, '/api/v1/games/next'],
	[8, '/api/v1/standings'],
	[8, '/api/v1/leaders'],
	[6, '/api/v1/teams/macomb-bomb-dogs'],
	[4, '/api/v1/teams'],
	[2, '/api/v1/announcements'],
	[2, '/api/v1/games']
];

export default function () {
	let pick = Math.random() * 100;
	const [, path] = pages.find(([share]) => (pick -= share) < 0) || pages[0];
	const r = http.get(`${base}${path}`, { tags: { name: path } });
	check(r, { 'answered 200': (res) => res.status === 200 });
	if (r.headers['X-Cache'] === 'hit') cached.add(1);
	sleep(1 + Math.random() * 2);
}
