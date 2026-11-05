.class public Lfx/Tries;
.super Ljava/lang/Object;


# direct methods
.method static t()V
    .registers 1

    :try_start_0
    nop

    :try_start_1
    nop
    :try_end_0
    .catch Ljava/lang/RuntimeException; {:try_start_0 .. :try_end_0} :catch_0
    .catch Ljava/lang/Exception; {:try_start_0 .. :try_end_0} :catch_1
    .catchall {:try_start_0 .. :try_end_0} :catchall_1

    :try_start_2
    nop
    :try_end_1
    .catchall {:try_start_1 .. :try_end_1} :catchall_0
    .catch Ljava/lang/RuntimeException; {:try_start_2 .. :try_end_1} :catch_0
    .catch Ljava/lang/Exception; {:try_start_2 .. :try_end_1} :catch_1
    .catchall {:try_start_2 .. :try_end_1} :catchall_1

    return-void

    :catch_0
    :catchall_0
    move-exception v0

    throw v0

    :catch_1
    :catchall_1
    move-exception v0

    return-void
.end method
