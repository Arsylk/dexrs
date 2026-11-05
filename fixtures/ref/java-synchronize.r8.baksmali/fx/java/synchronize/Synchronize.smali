.class public Lfx/java/synchronize/Synchronize;
.super Ljava/lang/Object;
.source "SourceFile"


# static fields
.field private static total:I


# instance fields
.field private count:I

.field private final lock:Ljava/lang/Object;


# direct methods
.method public constructor <init>()V
    .registers 2

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 6
    new-instance v0, Ljava/lang/Object;

    invoke-direct {v0}, Ljava/lang/Object;-><init>()V

    iput-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    return-void
.end method

.method public static blockOnClass()V
    .registers 2

    .line 27
    const-class v0, Lfx/java/synchronize/Synchronize;

    monitor-enter v0

    .line 28
    :try_start_0
    sget v1, Lfx/java/synchronize/Synchronize;->total:I

    add-int/lit8 v1, v1, 0x1

    sput v1, Lfx/java/synchronize/Synchronize;->total:I

    .line 29
    monitor-exit v0

    return-void

    :goto_0
    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v1

    :catchall_0
    move-exception v1

    goto :goto_0
.end method

.method public static declared-synchronized staticMethod(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    const-class v0, Lfx/java/synchronize/Synchronize;

    monitor-enter v0

    .line 39
    :try_start_0
    sget v1, Lfx/java/synchronize/Synchronize;->total:I

    add-int/2addr v1, p0

    sput v1, Lfx/java/synchronize/Synchronize;->total:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 40
    monitor-exit v0

    return v1

    :goto_0
    :try_start_1
    monitor-exit v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw p0

    :catchall_0
    move-exception p0

    goto :goto_0
.end method


# virtual methods
.method public block()V
    .registers 3

    .line 12
    iget-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter v0

    .line 13
    :try_start_0
    iget v1, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v1, v1, 0x1

    iput v1, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 14
    monitor-exit v0

    return-void

    :goto_0
    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw p0

    :catchall_0
    move-exception p0

    goto :goto_0
.end method

.method public blockInLoop(I)I
    .registers 5
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    const/4 v0, 0x0

    :goto_0
    if-ge v0, p1, :cond_0

    .line 97
    iget-object v1, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter v1

    .line 98
    :try_start_0
    iget v2, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/2addr v2, v0

    iput v2, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 99
    monitor-exit v1

    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    :goto_1
    monitor-exit v1
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw p0

    :catchall_0
    move-exception p0

    goto :goto_1

    .line 101
    :cond_0
    iget p0, p0, Lfx/java/synchronize/Synchronize;->count:I

    return p0
.end method

.method public blockOnThis(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 19
    monitor-enter p0

    .line 20
    :try_start_0
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/2addr v0, p1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 21
    monitor-exit p0

    return v0

    .line 22
    :goto_0
    monitor-exit p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw p1

    :catchall_0
    move-exception p1

    goto :goto_0
.end method

.method public blockWithTry(Ljava/lang/String;)I
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 74
    iget-object p0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter p0

    .line 76
    :try_start_0
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result p1
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    :try_start_1
    monitor-exit p0

    return p1

    .line 78
    :catch_0
    monitor-exit p0

    const/4 p0, -0x1

    return p0

    .line 80
    :goto_0
    monitor-exit p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw p1

    :catchall_0
    move-exception p1

    goto :goto_0
.end method

.method public callInside(Ljava/lang/Runnable;)V
    .registers 2
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .line 67
    iget-object p0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter p0

    .line 68
    :try_start_0
    invoke-interface {p1}, Ljava/lang/Runnable;->run()V

    .line 69
    monitor-exit p0

    return-void

    :goto_0
    monitor-exit p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw p1

    :catchall_0
    move-exception p1

    goto :goto_0
.end method

.method public declared-synchronized method()V
    .registers 2

    monitor-enter p0

    .line 34
    :try_start_0
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 35
    monitor-exit p0

    return-void

    :goto_0
    :try_start_1
    monitor-exit p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw v0

    :catchall_0
    move-exception v0

    goto :goto_0
.end method

.method public declared-synchronized methodThrows(Z)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "fail"
        }
    .end annotation

    monitor-enter p0

    if-nez p1, :cond_0

    .line 126
    :try_start_0
    iget p1, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 p1, p1, 0x1

    iput p1, p0, Lfx/java/synchronize/Synchronize;->count:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 127
    monitor-exit p0

    return-void

    .line 124
    :cond_0
    :try_start_1
    new-instance p1, Ljava/lang/IllegalStateException;

    const-string v0, "fail"

    invoke-direct {p1, v0}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw p1

    .line 127
    :goto_0
    monitor-exit p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw p1

    :catchall_0
    move-exception p1

    goto :goto_0
.end method

.method public nested(Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "a",
            "b"
        }
    .end annotation

    .line 45
    monitor-enter p1

    .line 46
    :try_start_0
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 47
    monitor-enter p2
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 48
    :try_start_1
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 49
    monitor-exit p2
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    add-int/lit8 v0, v0, 0x2

    .line 50
    :try_start_2
    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 51
    monitor-exit p1
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    return-void

    .line 49
    :goto_0
    :try_start_3
    monitor-exit p2
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_0

    :try_start_4
    throw p0

    :catchall_0
    move-exception p0

    goto :goto_0

    .line 51
    :goto_1
    monitor-exit p1
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_1

    throw p0

    :catchall_1
    move-exception p0

    goto :goto_1
.end method

.method public onExpression(Lfx/java/synchronize/Synchronize;)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "other"
        }
    .end annotation

    if-nez p1, :cond_0

    move-object p1, p0

    .line 106
    :cond_0
    iget-object p1, p1, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter p1

    .line 107
    :try_start_0
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 108
    monitor-exit p1

    return-void

    :goto_0
    monitor-exit p1
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw p0

    :catchall_0
    move-exception p0

    goto :goto_0
.end method

.method public returnInside(I)I
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "x"
        }
    .end annotation

    .line 56
    iget-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter v0

    if-lez p1, :cond_0

    .line 58
    :try_start_0
    monitor-exit v0

    return p1

    .line 60
    :cond_0
    iput p1, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 61
    monitor-exit v0

    return p1

    :goto_0
    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw p0

    :catchall_0
    move-exception p0

    goto :goto_0
.end method

.method public tryAroundBlock(Ljava/lang/Runnable;)V
    .registers 3
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .line 86
    :try_start_0
    iget-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    .line 87
    :try_start_1
    invoke-interface {p1}, Ljava/lang/Runnable;->run()V

    .line 88
    monitor-exit v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 90
    iget p1, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 p1, p1, 0x1

    iput p1, p0, Lfx/java/synchronize/Synchronize;->count:I

    return-void

    .line 88
    :goto_0
    :try_start_2
    monitor-exit v0
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    :try_start_3
    throw p1
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_1

    :catchall_0
    move-exception p1

    goto :goto_0

    :catchall_1
    move-exception p1

    .line 90
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 91
    throw p1
.end method

.method public waitNotify()V
    .registers 4
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/lang/InterruptedException;
        }
    .end annotation

    .line 113
    iget-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter v0

    .line 114
    :goto_0
    :try_start_0
    iget v1, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 117
    iget-object v2, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    if-nez v1, :cond_0

    .line 115
    invoke-virtual {v2}, Ljava/lang/Object;->wait()V

    goto :goto_0

    .line 117
    :cond_0
    invoke-virtual {v2}, Ljava/lang/Object;->notifyAll()V

    .line 118
    monitor-exit v0

    return-void

    :goto_1
    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw p0

    :catchall_0
    move-exception p0

    goto :goto_1
.end method
