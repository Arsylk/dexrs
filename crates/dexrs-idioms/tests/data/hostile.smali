# The source of hostile.dex, assembled with smali 3.0.10:
#   java -cp "<jadx>/lib/*" com.android.tools.smali.smali.Main a hostile.smali -o hostile.dex
# Type variables whose bounds lead back to themselves, which javac never writes but a
# Signature annotation can hold and dexrs-types keeps.

.class public Lp/Hostile;
.super Ljava/lang/Object;
.source "Hostile.java"

# <N extends N & N> String self(N n, boolean b)
.method public static self(Ljava/lang/Object;Z)Ljava/lang/String;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<N::TN;:TN;>(TN;Z)",
            "Ljava/lang/String;"
        }
    .end annotation
    .registers 3
    const-string v0, "s"
    return-object v0
.end method

# <A extends B & B, B extends A & A> String pair(A a, boolean b)
.method public static pair(Ljava/lang/Object;Z)Ljava/lang/String;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "<A::TB;:TB;B::TA;:TA;>(TA;Z)",
            "Ljava/lang/String;"
        }
    .end annotation
    .registers 3
    const-string v0, "s"
    return-object v0
.end method
