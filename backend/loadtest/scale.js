// Checks for several servers behind the load balancer (design §21), run by
// scale-test.sh: who answers, and whether a visitor can fake their address.
import http from 'k6/http';
import exec from 'k6/execution';

const base = 'http://lb:8088';
export const options = { vus: 1, iterations: 1 };

export default function () {
	const seen = {};
	for (let i = 0; i < 90; i++) {
		const name = http.get(`${base}/healthz`).json('server');
		seen[name] = (seen[name] || 0) + 1;
	}
	console.log(`RESULT servers ${Object.keys(seen).length} ${Object.values(seen).join(' ')}`);

	// Five messages, each claiming to come from a different address.
	let sent = 0;
	for (let i = 0; i < 5; i++) {
		const r = http.post(
			`${base}/api/v1/contact`,
			JSON.stringify({
				full_name: 'Scale Test',
				email: 'scale@example.com',
				subject: 'Scale test',
				message: 'Checking the visitor address.',
				turnstile_token: 't'
			}),
			{
				headers: {
					'content-type': 'application/json',
					origin: 'http://lba.test',
					'idempotency-key': `01999999-0000-4000-8000-${String(exec.vu.idInTest * 100 + i).padStart(12, '0')}`,
					'cf-connecting-ip': `203.0.113.${i + 1}`
				}
			}
		);
		if (r.status >= 200 && r.status < 300) sent++;
	}
	console.log(`RESULT sent ${sent}`);
}
