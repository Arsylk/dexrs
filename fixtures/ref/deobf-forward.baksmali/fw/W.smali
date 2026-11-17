.class public synthetic Lfw/W;
.super Ljava/lang/Object;
.source "W.java"


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 11
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static chain(IILjava/lang/StringBuilder;Ljava/lang/String;)Ljava/lang/StringBuilder;
    .registers 5
    .param p0, "off"    # I
    .param p1, "len"    # I
    .param p2, "sb"    # Ljava/lang/StringBuilder;
    .param p3, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0,
            0x0
        }
        names = {
            "off",
            "len",
            "sb",
            "s"
        }
    .end annotation

    .line 24
    invoke-static {p0, p1}, Lfw/Dec;->dec(II)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    invoke-virtual {v0, p3}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    move-result-object v0

    return-object v0
.end method

.method public static join(IILjava/lang/String;)Ljava/lang/String;
    .registers 4
    .param p0, "off"    # I
    .param p1, "len"    # I
    .param p2, "s"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "off",
            "len",
            "s"
        }
    .end annotation

    .line 29
    invoke-static {p0, p1}, Lfw/Dec;->dec(II)Ljava/lang/String;

    move-result-object v0

    invoke-static {v0, p2}, Lfw/Dec;->cat(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public static wrap(IILjava/lang/StringBuilder;)V
    .registers 4
    .param p0, "off"    # I
    .param p1, "len"    # I
    .param p2, "sb"    # Ljava/lang/StringBuilder;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "off",
            "len",
            "sb"
        }
    .end annotation

    .line 14
    invoke-static {p0, p1}, Lfw/Dec;->dec(II)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 15
    return-void
.end method

.method public static wrapStack(IILjava/lang/StringBuilder;)V
    .registers 4
    .param p0, "off"    # I
    .param p1, "len"    # I
    .param p2, "sb"    # Ljava/lang/StringBuilder;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "off",
            "len",
            "sb"
        }
    .end annotation

    .line 39
    invoke-static {p0, p1}, Lfw/Dec;->byCaller(II)Ljava/lang/String;

    move-result-object v0

    invoke-virtual {p2, v0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    .line 40
    return-void
.end method

.method public static declared-synchronized wrapSync(IILjava/lang/StringBuilder;)V
    .registers 5
    .param p0, "off"    # I
    .param p1, "len"    # I
    .param p2, "sb"    # Ljava/lang/StringBuilder;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "off",
            "len",
            "sb"
        }
    .end annotation

    const-class v0, Lfw/W;

    monitor-enter v0

    .line 34
    :try_start_0
    invoke-static {p0, p1}, Lfw/Dec;->dec(II)Ljava/lang/String;

    move-result-object v1

    invoke-virtual {p2, v1}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;
    :try_end_0
    .catchall {:try_start_0 .. :try_end_0} :catchall_0

    .line 35
    monitor-exit v0

    return-void

    .line 33
    .end local p0    # "off":I
    .end local p1    # "len":I
    .end local p2    # "sb":Ljava/lang/StringBuilder;
    :catchall_0
    move-exception p0

    :try_start_1
    monitor-exit v0
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0

    throw p0
.end method
