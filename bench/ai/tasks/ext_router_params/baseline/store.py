from dataclasses import dataclass, field


@dataclass
class User:
    """A user and their posts, oldest first."""
    name: str
    display: str
    posts: list[str] = field(default_factory=list)


class StoreError(Exception):
    """Why a store operation failed: kind is "no_user", "user_exists" or "no_post" (number is set)."""

    def __init__(self, kind: str, name: str, number: int | None = None):
        super().__init__(kind, name, number)
        self.kind = kind
        self.name = name
        self.number = number


class Store:
    """Every user by name, in the order they were created."""

    def __init__(self):
        self.users: dict[str, User] = {}

    def user(self, name: str) -> User:
        """The user called `name`; raises StoreError."""
        if name not in self.users:
            raise StoreError("no_user", name)
        return self.users[name]

    def add_user(self, name: str, display: str) -> None:
        """Adds a user with no posts; raises StoreError."""
        if name in self.users:
            raise StoreError("user_exists", name)
        self.users[name] = User(name=name, display=display)

    def remove_user(self, name: str) -> None:
        """Removes a user and their posts; raises StoreError."""
        self.user(name)
        del self.users[name]

    def add_post(self, name: str, text: str) -> int:
        """Adds a post to a user and returns its number: 1 for their first post. Raises StoreError."""
        user = self.user(name)
        user.posts.append(text)
        return len(user.posts)

    def post(self, name: str, number: int) -> str:
        """A user's post by number, counting from 1. Raises StoreError."""
        user = self.user(name)
        if number < 1 or number > len(user.posts):
            raise StoreError("no_post", name, number)
        return user.posts[number - 1]


def explain_store(error: StoreError) -> str:
    """A message for people: "no user `bob`", "user `ada` already exists" or "no post 3 by `ada`"."""
    match error.kind:
        case "no_user":
            return f"no user `{error.name}`"
        case "user_exists":
            return f"user `{error.name}` already exists"
        case "no_post":
            return f"no post {error.number} by `{error.name}`"
    raise ValueError(f"unknown StoreError kind {error.kind!r}")


def store_status(error: StoreError) -> int:
    """The status code for a store error: 409 when the user already exists, otherwise 404."""
    return 409 if error.kind == "user_exists" else 404
