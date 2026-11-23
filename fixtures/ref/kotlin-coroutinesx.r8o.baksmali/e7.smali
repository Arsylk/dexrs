.class public final Le7;
.super Lc;
.source "r8-map-id-d7e70f5f5328aa3d107365cfdb4ad048c82b029c680380c58b027c143902cb4c"

# interfaces
.implements Lc0;
.implements Lv7;


# instance fields
.field public final e:Ls;


# direct methods
.method public constructor <init>(Ll1;Ls;)V
    .registers 4

    .line 1
    const/4 v0, 0x1

    .line 2
    invoke-direct {p0, p1, v0}, Lc;-><init>(Ll1;Z)V

    .line 3
    .line 4
    .line 5
    iput-object p2, p0, Le7;->e:Ls;

    .line 6
    .line 7
    return-void
.end method


# virtual methods
.method public final T(Ljava/lang/Throwable;Z)V
    .registers 4

    .line 1
    iget-object v0, p0, Le7;->e:Ls;

    .line 2
    .line 3
    invoke-virtual {v0, p1}, Ls;->h(Ljava/lang/Throwable;)Z

    .line 4
    .line 5
    .line 6
    move-result v0

    .line 7
    if-nez v0, :cond_0

    .line 8
    .line 9
    if-nez p2, :cond_0

    .line 10
    .line 11
    iget-object p0, p0, Lc;->d:Ll1;

    .line 12
    .line 13
    invoke-static {p0, p1}, Ly7;->f(Ll1;Ljava/lang/Throwable;)V

    .line 14
    .line 15
    .line 16
    :cond_0
    return-void
.end method

.method public final U(Ljava/lang/Object;)V
    .registers 2

    .line 1
    check-cast p1, Lc9;

    .line 2
    .line 3
    iget-object p0, p0, Le7;->e:Ls;

    .line 4
    .line 5
    const/4 p1, 0x0

    .line 6
    invoke-virtual {p0, p1}, Ls;->h(Ljava/lang/Throwable;)Z

    .line 7
    .line 8
    .line 9
    return-void
.end method

.method public final h(Ljava/lang/Throwable;)Z
    .registers 2

    .line 1
    iget-object p0, p0, Le7;->e:Ls;

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Ls;->h(Ljava/lang/Throwable;)Z

    .line 4
    .line 5
    .line 6
    move-result p0

    .line 7
    return p0
.end method

.method public final o(Lg2;)Ljava/lang/Object;
    .registers 2

    .line 1
    iget-object p0, p0, Le7;->e:Ls;

    .line 2
    .line 3
    invoke-virtual {p0, p1}, Ls;->o(Lg2;)Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    return-object p0
.end method

.method public final q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;
    .registers 3

    .line 1
    iget-object p0, p0, Le7;->e:Ls;

    .line 2
    .line 3
    invoke-interface {p0, p1, p2}, Lv7;->q(Ljava/lang/Object;Ln8;)Ljava/lang/Object;

    .line 4
    .line 5
    .line 6
    move-result-object p0

    .line 7
    return-object p0
.end method
