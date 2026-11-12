.class public final Lcom/yausername/youtubedl_android/StringFog;
.super Ljava/lang/Object;
.source "StringFog.java"


# static fields
.field private static final IMPL:Lcom/github/megatronking/stringfog/xor/StringFogImpl;


# direct methods
.method static constructor <clinit>()V
    .registers 1

    .line 6
    new-instance v0, Lcom/github/megatronking/stringfog/xor/StringFogImpl;

    invoke-direct {v0}, Lcom/github/megatronking/stringfog/xor/StringFogImpl;-><init>()V

    sput-object v0, Lcom/yausername/youtubedl_android/StringFog;->IMPL:Lcom/github/megatronking/stringfog/xor/StringFogImpl;

    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 5
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static decrypt([B[B)Ljava/lang/String;
    .registers 3
    .param p0, "value"    # [B
    .param p1, "key"    # [B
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
    sget-object v0, Lcom/yausername/youtubedl_android/StringFog;->IMPL:Lcom/github/megatronking/stringfog/xor/StringFogImpl;

    invoke-virtual {v0, p0, p1}, Lcom/github/megatronking/stringfog/xor/StringFogImpl;->decrypt([B[B)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method
