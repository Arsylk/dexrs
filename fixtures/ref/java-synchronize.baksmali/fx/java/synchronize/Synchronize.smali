.class public Lfx/java/synchronize/Synchronize;
.super Ljava/lang/Object;
.source "Synchronize.java"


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

    .line 30
    return-void

    .line 29
    :catchall_0
    move-exception v1

    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v1
.end method

.method public static declared-synchronized staticMethod(I)I
    .registers 3
    .param p0, "x"    # I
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

    .line 40
    sget v1, Lfx/java/synchronize/Synchronize;->total:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    monitor-exit v0

    return v1

    .line 38
    .end local p0    # "x":I
    :catchall_0
    move-exception p0

    :try_start_1
    monitor-exit v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw p0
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

    .line 15
    return-void

    .line 14
    :catchall_0
    move-exception v1

    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v1
.end method

.method public blockInLoop(I)I
    .registers 5
    .param p1, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 96
    const/4 v0, 0x0

    .local v0, "i":I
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

    .line 96
    add-int/lit8 v0, v0, 0x1

    goto :goto_0

    .line 99
    :catchall_0
    move-exception v2

    monitor-exit v1
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v2

    .line 101
    .end local v0    # "i":I
    :cond_0
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    return v0
.end method

.method public blockOnThis(I)I
    .registers 3
    .param p1, "x"    # I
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
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    monitor-exit p0

    return v0

    .line 22
    :catchall_0
    move-exception v0

    monitor-exit p0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v0
.end method

.method public blockWithTry(Ljava/lang/String;)I
    .registers 4
    .param p1, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "s"
        }
    .end annotation

    .line 74
    iget-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter v0

    .line 76
    :try_start_0
    invoke-static {p1}, Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I

    move-result v1
    :try_end_0
    .catch Ljava/lang/NumberFormatException; {:try_start_0 .. :try_end_0} :catch_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    :try_start_1
    monitor-exit v0

    return v1

    .line 80
    :catchall_0
    move-exception v1

    goto :goto_0

    .line 77
    :catch_0
    move-exception v1

    .line 78
    .local v1, "e":Ljava/lang/NumberFormatException;
    monitor-exit v0

    const/4 v0, -0x1

    return v0

    .line 80
    .end local v1    # "e":Ljava/lang/NumberFormatException;
    :goto_0
    monitor-exit v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw v1
.end method

.method public callInside(Ljava/lang/Runnable;)V
    .registers 4
    .param p1, "r"    # Ljava/lang/Runnable;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "r"
        }
    .end annotation

    .line 67
    iget-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    monitor-enter v0

    .line 68
    :try_start_0
    invoke-interface {p1}, Ljava/lang/Runnable;->run()V

    .line 69
    monitor-exit v0

    .line 70
    return-void

    .line 69
    :catchall_0
    move-exception v1

    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v1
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

    .line 33
    .end local p0    # "this":Lfx/java/synchronize/Synchronize;
    :catchall_0
    move-exception v0

    :try_start_1
    monitor-exit p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw v0
.end method

.method public declared-synchronized methodThrows(Z)V
    .registers 4
    .param p1, "fail"    # Z
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "fail"
        }
    .end annotation

    monitor-enter p0

    .line 123
    if-nez p1, :cond_0

    .line 126
    :try_start_0
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 127
    monitor-exit p0

    return-void

    .line 122
    .end local p0    # "this":Lfx/java/synchronize/Synchronize;
    .end local p1    # "fail":Z
    :catchall_0
    move-exception p1

    goto :goto_0

    .line 124
    .restart local p1    # "fail":Z
    :cond_0
    :try_start_1
    new-instance v0, Ljava/lang/IllegalStateException;

    const-string v1, "fail"

    invoke-direct {v0, v1}, Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V

    throw v0

    .line 122
    .end local p1    # "fail":Z
    :goto_0
    monitor-exit p0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw p1
.end method

.method public nested(Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 4
    .param p1, "a"    # Ljava/lang/Object;
    .param p2, "b"    # Ljava/lang/Object;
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

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 49
    monitor-exit p2
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    .line 50
    :try_start_2
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 51
    monitor-exit p1
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_1

    .line 52
    return-void

    .line 49
    :catchall_0
    move-exception v0

    :try_start_3
    monitor-exit p2
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_0

    .end local p1    # "a":Ljava/lang/Object;
    .end local p2    # "b":Ljava/lang/Object;
    :try_start_4
    throw v0

    .line 51
    .restart local p1    # "a":Ljava/lang/Object;
    .restart local p2    # "b":Ljava/lang/Object;
    :catchall_1
    move-exception v0

    monitor-exit p1
    :try_end_4
    .catchall {:try_start_4 .. :try_end_4} :catchall_1

    throw v0
.end method

.method public onExpression(Lfx/java/synchronize/Synchronize;)V
    .registers 4
    .param p1, "other"    # Lfx/java/synchronize/Synchronize;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "other"
        }
    .end annotation

    .line 106
    if-nez p1, :cond_0

    iget-object v0, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    goto :goto_0

    :cond_0
    iget-object v0, p1, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    :goto_0
    monitor-enter v0

    .line 107
    :try_start_0
    iget v1, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v1, v1, 0x1

    iput v1, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 108
    monitor-exit v0

    .line 109
    return-void

    .line 108
    :catchall_0
    move-exception v1

    monitor-exit v0
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    throw v1
.end method

.method public returnInside(I)I
    .registers 4
    .param p1, "x"    # I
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

    .line 57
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
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 62
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    return v0

    .line 61
    :catchall_0
    move-exception v1

    :try_start_1
    monitor-exit v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw v1
.end method

.method public tryAroundBlock(Ljava/lang/Runnable;)V
    .registers 4
    .param p1, "r"    # Ljava/lang/Runnable;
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
    iget v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 91
    nop

    .line 92
    return-void

    .line 88
    :catchall_0
    move-exception v1

    :try_start_2
    monitor-exit v0
    :try_end_2
    .catchall {:try_start_2 .. :try_end_2} :catchall_0

    .end local p1    # "r":Ljava/lang/Runnable;
    :try_start_3
    throw v1
    :try_end_3
    .catchall {:try_start_3 .. :try_end_3} :catchall_1

    .line 90
    .restart local p1    # "r":Ljava/lang/Runnable;
    :catchall_1
    move-exception v0

    iget v1, p0, Lfx/java/synchronize/Synchronize;->count:I

    add-int/lit8 v1, v1, 0x1

    iput v1, p0, Lfx/java/synchronize/Synchronize;->count:I

    .line 91
    throw v0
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
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 117
    iget-object v2, p0, Lfx/java/synchronize/Synchronize;->lock:Ljava/lang/Object;

    .line 114
    if-nez v1, :cond_0

    .line 115
    :try_start_1
    invoke-virtual {v2}, Ljava/lang/Object;->wait()V

    goto :goto_0

    .line 117
    :cond_0
    invoke-virtual {v2}, Ljava/lang/Object;->notifyAll()V

    .line 118
    monitor-exit v0

    .line 119
    return-void

    .line 118
    :catchall_0
    move-exception v1

    monitor-exit v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw v1
.end method
