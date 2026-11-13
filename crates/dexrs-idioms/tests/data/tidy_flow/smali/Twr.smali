.class public Ltf/Twr;
.super Ljava/lang/Object;
.source "Twr.java"


# annotations
.annotation system Ldalvik/annotation/MemberClasses;
    value = {
        Ltf/Twr$Res;
    }
.end annotation


# direct methods
.method public constructor <init>()V
    .registers 1

    .line 10
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static g7(I)I
    .registers 5
    .param p0, "n"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "n"
        }
    .end annotation

    .line 31
    mul-int/lit8 v0, p0, 0x7

    .line 33
    .local v0, "out":I
    :try_start_2
    new-instance v1, Ltf/Twr$Res;

    invoke-direct {v1, p0}, Ltf/Twr$Res;-><init>(I)V
    :try_end_7
    .catch Ljava/io/IOException; {:try_start_2 .. :try_end_7} :catch_1d

    .line 34
    .local v1, "r":Ltf/Twr$Res;
    :try_start_7
    invoke-virtual {v1, p0}, Ltf/Twr$Res;->work(I)I

    move-result v2
    :try_end_b
    .catchall {:try_start_7 .. :try_end_b} :catchall_13

    move p0, v2

    .line 35
    :try_start_c
    invoke-virtual {v1}, Ltf/Twr$Res;->close()V
    :try_end_f
    .catch Ljava/io/IOException; {:try_start_c .. :try_end_f} :catch_1d

    .line 37
    .end local v1    # "r":Ltf/Twr$Res;
    nop

    .line 38
    add-int/lit8 v0, p0, 0x5

    goto :goto_1f

    .line 33
    .restart local v1    # "r":Ltf/Twr$Res;
    :catchall_13
    move-exception v2

    :try_start_14
    invoke-virtual {v1}, Ltf/Twr$Res;->close()V
    :try_end_17
    .catchall {:try_start_14 .. :try_end_17} :catchall_18

    goto :goto_1c

    :catchall_18
    move-exception v3

    :try_start_19
    invoke-virtual {v2, v3}, Ljava/lang/Throwable;->addSuppressed(Ljava/lang/Throwable;)V

    .end local v0    # "out":I
    .end local p0    # "n":I
    :goto_1c
    throw v2
    :try_end_1d
    .catch Ljava/io/IOException; {:try_start_19 .. :try_end_1d} :catch_1d

    .line 35
    .end local v1    # "r":Ltf/Twr$Res;
    .restart local v0    # "out":I
    .restart local p0    # "n":I
    :catch_1d
    move-exception v1

    .line 36
    .local v1, "e":Ljava/io/IOException;
    nop

    .line 40
    .end local v1    # "e":Ljava/io/IOException;
    :goto_1f
    return v0
.end method
