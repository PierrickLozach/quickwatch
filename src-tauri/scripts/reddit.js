/*
 * Reads a Reddit page (listing or comment thread) rendered by Reddit's own
 * web components. Evaluated by Quickwatch in a hidden window; returns a JSON
 * string, or null while the page is still loading.
 */
(() => {
	const text = (node, max = 4000) =>
		node ? String(node.innerText || node.textContent || '').replace(/\s+\n/g, '\n').trim().slice(0, max) : '';
	const num = (value) => {
		const n = parseInt(String(value ?? '').replace(/[^\d-]/g, ''), 10);
		return Number.isFinite(n) ? n : 0;
	};

	if (/blocked|whoa there/i.test(document.title) && !document.querySelector('shreddit-post')) {
		return JSON.stringify({ blocked: true });
	}

	// Bold, italic, links and list items are where people put titles.
	const marks = (root) =>
		root
			? [...root.querySelectorAll('strong, b, em, i, a, li, h1, h2, h3')]
					.map((node) => text(node, 160))
					.filter((value) => value && value.length <= 160)
					.slice(0, 40)
			: [];

	const posts = [...document.querySelectorAll('shreddit-post')].slice(0, 60).map((post) => ({
		id: post.getAttribute('id') || post.getAttribute('thingid') || '',
		title: (post.getAttribute('post-title') || '').slice(0, 500),
		permalink: post.getAttribute('permalink') || '',
		score: num(post.getAttribute('score')),
		comments: num(post.getAttribute('comment-count')),
		created: post.getAttribute('created-timestamp') || '',
		subreddit: post.getAttribute('subreddit-prefixed-name') || '',
		body: text(post.querySelector('[slot="text-body"]'), 3000),
		marks: marks(post.querySelector('[slot="text-body"]'))
	}));

	// The text of a comment, not of its replies (they are nested inside it).
	const commentBody = (comment) => {
		const id = comment.getAttribute('thingid');
		const byId = id && document.getElementById(id + '-comment-rtjson-content');
		if (byId) return byId;
		for (const node of comment.querySelectorAll('[slot="comment"], [id$="-comment-rtjson-content"], .md')) {
			if (node.closest('shreddit-comment') === comment) return node;
		}
		return null;
	};

	const comments = [...document.querySelectorAll('shreddit-comment')].slice(0, 300).map((comment) => ({
		id: comment.getAttribute('thingid') || '',
		author: comment.getAttribute('author') || '',
		score: num(comment.getAttribute('score')),
		depth: num(comment.getAttribute('depth')),
		body: text(commentBody(comment), 3000),
		marks: marks(commentBody(comment))
	}));

	const ready = document.readyState === 'complete';
	if (!posts.length && !comments.length && !ready) {
		return null;
	}
	return JSON.stringify({ blocked: false, ready, url: location.href, posts, comments });
})();
