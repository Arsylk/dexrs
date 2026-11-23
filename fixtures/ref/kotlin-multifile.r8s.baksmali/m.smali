.class public final Lm;
.super Ljava/lang/Object;
.source "r8-map-id-6288727a7475117dbec75803ff1302584ab5ab6b47e7cb7fed05705abf6526f2"

# interfaces
.implements Ljava/io/Serializable;


# instance fields
.field public a:Lfx/kotlin/multifile/a;

.field public volatile b:Ljava/lang/Object;

.field public final c:Ljava/lang/Object;


# direct methods
.method public constructor <init>(Lfx/kotlin/multifile/a;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Lm;->a:Lfx/kotlin/multifile/a;

    .line 5
    .line 6
    sget-object p1, Ln;->a:Ln;

    .line 7
    .line 8
    iput-object p1, p0, Lm;->b:Ljava/lang/Object;

    .line 9
    .line 10
    iput-object p0, p0, Lm;->c:Ljava/lang/Object;

    .line 11
    .line 12
    return-void
.end method


# virtual methods
.method public final a()Ljava/lang/Object;
    .registers 4

    .line 1
    iget-object v0, p0, Lm;->b:Ljava/lang/Object;

    .line 2
    .line 3
    sget-object v1, Ln;->a:Ln;

    .line 4
    .line 5
    if-eq v0, v1, :cond_0

    .line 6
    .line 7
    return-object v0

    .line 8
    :cond_0
    iget-object v0, p0, Lm;->c:Ljava/lang/Object;

    .line 9
    .line 10
    monitor-enter v0

    .line 11
    :try_start_0
    iget-object v2, p0, Lm;->b:Ljava/lang/Object;

    .line 12
    .line 13
    if-ne v2, v1, :cond_1

    .line 14
    .line 15
    iget-object v1, p0, Lm;->a:Lfx/kotlin/multifile/a;

    .line 16
    .line 17
    invoke-virtual {v1}, Ljava/lang/Object;->getClass()Ljava/lang/Class;

    .line 18
    .line 19
    .line 20
    invoke-virtual {v1}, Lfx/kotlin/multifile/a;->a()V

    .line 21
    .line 22
    .line 23
    const-string v2, "lazya"

    .line 24
    .line 25
    iput-object v2, p0, Lm;->b:Ljava/lang/Object;

    .line 26
    .line 27
    const/4 v1, 0x0

    .line 28
    iput-object v1, p0, Lm;->a:Lfx/kotlin/multifile/a;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 29
    .line 30
    :cond_1
    monitor-exit v0

    .line 31
    return-object v2

    .line 32
    :catchall_0
    move-exception p0

    .line 33
    monitor-exit v0

    .line 34
    throw p0
.end method

.method public final toString()Ljava/lang/String;
    .registers 3

    .line 1
    iget-object v0, p0, Lm;->b:Ljava/lang/Object;

    .line 2
    .line 3
    sget-object v1, Ln;->a:Ln;

    .line 4
    .line 5
    if-eq v0, v1, :cond_0

    .line 6
    .line 7
    invoke-virtual {p0}, Lm;->a()Ljava/lang/Object;

    .line 8
    .line 9
    .line 10
    move-result-object p0

    .line 11
    invoke-static {p0}, Ljava/lang/String;->valueOf(Ljava/lang/Object;)Ljava/lang/String;

    .line 12
    .line 13
    .line 14
    move-result-object p0

    .line 15
    return-object p0

    .line 16
    :cond_0
    const-string p0, "Lazy value not initialized yet."

    .line 17
    .line 18
    return-object p0
.end method
