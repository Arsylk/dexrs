.class public final Lj0;
.super Ll0;
.source "r8-map-id-bece0357e7bcb30281d152cb18bba5c2dc9a499987735ca0838444cb7867db98"

# interfaces
.implements Lg0;
.implements Lh;


# virtual methods
.method public final a()Ljava/lang/Object;
    .registers 1

    .line 1
    invoke-virtual {p0}, Lj0;->d()V

    .line 2
    .line 3
    .line 4
    const/4 p0, 0x0

    .line 5
    throw p0
.end method

.method public final d()V
    .registers 2

    .line 1
    iget-boolean v0, p0, Lr0;->f:Z

    .line 2
    .line 3
    if-nez v0, :cond_3

    .line 4
    .line 5
    if-eqz v0, :cond_0

    .line 6
    .line 7
    :goto_0
    move-object v0, p0

    .line 8
    goto :goto_1

    .line 9
    :cond_0
    iget-object v0, p0, Lr0;->a:Lf0;

    .line 10
    .line 11
    if-nez v0, :cond_1

    .line 12
    .line 13
    invoke-virtual {p0}, Lr0;->b()Lf0;

    .line 14
    .line 15
    .line 16
    iput-object p0, p0, Lr0;->a:Lf0;

    .line 17
    .line 18
    goto :goto_0

    .line 19
    :cond_1
    :goto_1
    if-eq v0, p0, :cond_2

    .line 20
    .line 21
    check-cast v0, Lg0;

    .line 22
    .line 23
    check-cast v0, Lj0;

    .line 24
    .line 25
    invoke-virtual {v0}, Lj0;->d()V

    .line 26
    .line 27
    .line 28
    return-void

    .line 29
    :cond_2
    new-instance p0, Lh0;

    .line 30
    .line 31
    const-string v0, "Kotlin reflection implementation is not found at runtime. Make sure you have kotlin-reflect.jar in the classpath"

    .line 32
    .line 33
    invoke-direct {p0, v0}, Ljava/lang/Error;-><init>(Ljava/lang/String;)V

    .line 34
    .line 35
    .line 36
    throw p0

    .line 37
    :cond_3
    new-instance p0, Ljava/lang/UnsupportedOperationException;

    .line 38
    .line 39
    const-string v0, "Kotlin reflection is not yet supported for synthetic Java properties. Please follow/upvote https://youtrack.jetbrains.com/issue/KT-55980"

    .line 40
    .line 41
    invoke-direct {p0, v0}, Ljava/lang/UnsupportedOperationException;-><init>(Ljava/lang/String;)V

    .line 42
    .line 43
    .line 44
    throw p0
.end method
