.class public Lbl/NoCtorPlain;
.super Lbl/Log;

# No constructor, but Log has a public one without parameters: javac's default constructor
# compiles, and none is synthesised.

.method public static plus(I)I
    .registers 2
    add-int/lit8 v0, p0, 0x1
    return v0
.end method
