.class public final Lobf/Api;
.super Ljava/lang/Object;
.source "Api.java"


# static fields
.field static final IMPL:Lobf/Unfog;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 6
    new-instance v0, Lobf/Unfog;

    invoke-direct {v0}, Lobf/Unfog;-><init>()V

    sput-object v0, Lobf/Api;->IMPL:Lobf/Unfog;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static get(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;
    .registers 5
    .param p0, "value"    # Ljava/lang/String;
    .param p1, "key"    # Ljava/lang/String;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "value",
            "key"
        }
    .end annotation

    .line 9
    sget-object v0, Lobf/Api;->IMPL:Lobf/Unfog;

    invoke-static {p0}, Lobf/Codec;->decode(Ljava/lang/String;)[B

    move-result-object v1

    invoke-static {p1}, Lobf/Codec;->decode(Ljava/lang/String;)[B

    move-result-object v2

    invoke-virtual {v0, v1, v2}, Lobf/Unfog;->unwrap([B[B)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
